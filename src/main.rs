use calamine::{open_workbook, Reader, Xlsx, Data};
use serde::Serialize;
use std::collections::HashMap;
use std::fs;
use std::path::Path;
use axum::{routing::get, Json, Router};
use tower_http::cors::{Any, CorsLayer};
use regex::Regex;

#[derive(Serialize)]
struct DashboardData {
    accounts: Vec<AccountReport>,
    market_prices: HashMap<String, MarketPrice>,
}

#[derive(Serialize, Clone)]
struct AccountReport {
    account_id: String,
    file: String,
    currency: String,
    deposits: f64,
    net_cash_flow: f64,
    holdings: HashMap<String, f64>,
}

#[derive(Serialize)]
struct MarketPrice {
    price: f64,
    currency: String,
}

#[tokio::main]
async fn main() {
    let cors = CorsLayer::new().allow_origin(Any).allow_methods(Any);
    let app = Router::new().route("/api/portfolio", get(portfolio_handler)).layer(cors);
    let addr = "0.0.0.0:8080";
    let listener = tokio::net::TcpListener::bind(addr).await.unwrap();
    println!("Serwer API nasłuchuje na http://localhost:8080/api/portfolio");
    axum::serve(listener, app).await.unwrap();
}

async fn portfolio_handler() -> Json<DashboardData> {
    let accounts = get_portfolio_data();
    
    let mut all_tickers = Vec::new();
    for acc in &accounts {
        for ticker in acc.holdings.keys() {
            if !all_tickers.contains(ticker) {
                all_tickers.push(ticker.clone());
            }
        }
    }

    let market_prices = fetch_market_prices(all_tickers).await;

    Json(DashboardData { accounts, market_prices })
}

// Rygorystyczne mapowanie giełd europejskich
fn xtb_to_yahoo(xtb: &str) -> String {
    // Twarde nadpisania dla specyficznej nomenklatury
    match xtb {
        "BRKB.US" => return "BRK-B".to_string(),
        "NOVOB.DK" => return "NOVO-B.CO".to_string(),
        _ => {}
    }

    if xtb.ends_with(".US") {
        xtb.replace(".US", "")
    } else if xtb.ends_with(".PL") {
        xtb.replace(".PL", ".WA")
    } else if xtb.ends_with(".DE") {
        xtb.to_string() 
    } else if xtb.ends_with(".UK") {
        xtb.replace(".UK", ".L")
    } else if xtb.ends_with(".NL") {
        xtb.replace(".NL", ".AS")
    } else if xtb.ends_with(".FR") {
        xtb.replace(".FR", ".PA")
    } else if xtb.ends_with(".SE") {
        xtb.replace(".SE", ".ST")
    } else if xtb.ends_with(".DK") {
        xtb.replace(".DK", ".CO")
    } else {
        xtb.to_string()
    }
}

// Współbieżne zapytania HTTP do otwartego API v8
async fn fetch_market_prices(tickers: Vec<String>) -> HashMap<String, MarketPrice> {
    let mut prices = HashMap::new();
    if tickers.is_empty() { return prices; }

    let client = reqwest::Client::builder()
        .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36")
        .build()
        .unwrap();
    
    println!(">>> Współbieżne pobieranie notowań z Yahoo v8 dla {} aktywów...", tickers.len());

    let mut handles = Vec::new();

    for ticker in tickers.clone() {
        let client = client.clone();
        let xtb_ticker = ticker.clone();
        
        let handle = tokio::spawn(async move {
            let yahoo_sym = xtb_to_yahoo(&xtb_ticker);
            let url = format!("https://query2.finance.yahoo.com/v8/finance/chart/{}?interval=1d&range=1d", yahoo_sym);
            
            if let Ok(res) = client.get(&url).send().await {
                if let Ok(json) = res.json::<serde_json::Value>().await {
                    if let Some(meta) = json["chart"]["result"][0]["meta"].as_object() {
                        if let (Some(price), Some(currency)) = (
                            meta.get("regularMarketPrice").and_then(|v| v.as_f64()), 
                            meta.get("currency").and_then(|v| v.as_str())
                        ) {
                            return Some((xtb_ticker, MarketPrice { price, currency: currency.to_string() }));
                        }
                    }
                }
            }
            None
        });
        handles.push(handle);
    }

    for handle in handles {
        if let Ok(Some((ticker, market_price))) = handle.await {
            prices.insert(ticker, market_price);
        }
    }
    
// FALLBACK LEDGER: 
    // Jeśli Yahoo w ogóle nie obsługuje spółki (NewConnect) lub padło na rate-limicie,
    // wpisujemy ostatnią znaną wycenę ręcznie, aby nie zerować portfela.
    let mut fallbacks = HashMap::new();
    fallbacks.insert("KMB.PL".to_string(), MarketPrice { price: 0.84, currency: "PLN".to_string() }); 
    fallbacks.insert("CCC.PL".to_string(), MarketPrice { price: 140.0, currency: "PLN".to_string() }); 
    fallbacks.insert("FI.US".to_string(), MarketPrice { price: 150.0, currency: "USD".to_string() }); 
    fallbacks.insert("BTEC.DE".to_string(), MarketPrice { price: 28.0, currency: "EUR".to_string() }); 

    for (ticker, fallback_price) in fallbacks {
        if !prices.contains_key(&ticker) && tickers.contains(&ticker) {
            println!(">>> Brak danych z Yahoo. Nakładam wycenę ratunkową (Fallback) dla: {}", ticker);
            prices.insert(ticker, fallback_price);
        }
    }
    
    println!(">>> Sukces! Pobrano {}/{} wycen rynkowych.", prices.len(), tickers.len());
    prices
}

fn get_portfolio_data() -> Vec<AccountReport> {
    let mut all_reports = Vec::new();
    if let Ok(entries) = fs::read_dir(".") {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                let folder_name = path.file_name().unwrap().to_string_lossy().to_string();
                if folder_name == "src" || folder_name == "target" { continue; }
                if let Ok(sub_entries) = fs::read_dir(&path) {
                    for sub_entry in sub_entries.flatten() {
                        let file_path = sub_entry.path();
                        if file_path.extension().and_then(|s| s.to_str()) == Some("xlsx") {
                            let file_name = file_path.file_name().unwrap().to_string_lossy().to_string();
                            if let Some(report) = process_excel_file(&file_path, &folder_name, &file_name) {
                                all_reports.push(report);
                            }
                        }
                    }
                }
            }
        }
    }
    all_reports
}

fn process_excel_file(path: &Path, account_id: &str, file_name: &str) -> Option<AccountReport> {
    let mut workbook: Xlsx<_> = open_workbook(path).ok()?;
    let currency = if file_name.contains("usd") { "USD" } else if file_name.contains("eur") { "EUR" } else { "PLN" };

    let mut net_funding = 0.0;
    let mut net_cash_flow = 0.0;
    let mut holdings: HashMap<String, f64> = HashMap::new();

    let re_vol = Regex::new(r"([0-9]*\.?[0-9]+)").unwrap();
    let mut overrides: HashMap<&str, f64> = HashMap::new();
    overrides.insert("ATO.FR", 0.0); 

    // Rygorystyczny mikro-parser do zanieczyszczonych komórek Excela
    let parse_val = |data: &Data| -> f64 {
        match data {
            Data::Float(f) => *f,
            Data::Int(i) => *i as f64,
            Data::String(s) => {
                let is_negative = s.contains('-') || s.contains('\u{2212}') || s.contains('\u{2013}') || s.contains('(');
                let mut clean = String::new();
                if is_negative { clean.push('-'); }
                for c in s.chars() {
                    if c.is_ascii_digit() { clean.push(c); }
                    else if c == ',' || c == '.' { clean.push('.'); }
                }
                clean.parse::<f64>().unwrap_or(0.0)
            },
            _ => 0.0
        }
    };

    // ETAP 1: Agregacja Gotówki i Zakupów (Arkusz: Cash Operations)
    if let Ok(range) = workbook.worksheet_range("Cash Operations") {
        let headers = range.rows().nth(4).unwrap_or(&[]);
        let type_idx = find_col_idx(headers, "Type").unwrap_or(0);
        let ticker_idx = find_col_idx(headers, "Ticker").unwrap_or(1);
        let amount_idx = find_col_idx(headers, "Amount").unwrap_or(4);
        let comment_idx = find_col_idx(headers, "Comment").unwrap_or(6);

        for row in range.rows().skip(5) {
            let op_type = match row.get(type_idx) { Some(Data::String(s)) => s.clone(), _ => String::new() };
            let ticker = match row.get(ticker_idx) { Some(Data::String(s)) => s.clone(), _ => String::new() };
            let comment = match row.get(comment_idx) { Some(Data::String(s)) => s.clone(), _ => String::new() };
            
            // Aplikacja parsera do kwot
            let amount = parse_val(row.get(amount_idx).unwrap_or(&Data::Empty));

            let op_lower = op_type.to_lowercase();
            net_cash_flow += amount;

            if op_lower.contains("deposit") || op_lower.contains("withdrawal") || op_lower.contains("transfer") {
                net_funding += amount; 
            }

            if !ticker.is_empty() {
                if op_lower.contains("purchase") || op_lower.contains("buy") {
                    if let Some(caps) = re_vol.captures(&comment) {
                        if let Ok(vol) = caps[1].parse::<f64>() { 
                            *holdings.entry(ticker.clone()).or_insert(0.0) += vol; 
                        }
                    }
                }
            }
        }
    }

    // ETAP 2: Rygorystyczne odejmowanie sprzedanego wolumenu (Arkusz: Closed Positions)
    if let Ok(range) = workbook.worksheet_range("Closed Positions") {
        let headers = range.rows().nth(4).unwrap_or(&[]);
        let ticker_idx = find_col_idx(headers, "Ticker").unwrap_or(2);
        let volume_idx = find_col_idx(headers, "Volume").unwrap_or(4);

        for row in range.rows().skip(5) {
            let ticker = match row.get(ticker_idx) { Some(Data::String(s)) => s.clone(), _ => String::new() };
            
            // Aplikacja parsera do wolumenu (usunięto poleganie na zawodnych stringach)
            let volume = parse_val(row.get(volume_idx).unwrap_or(&Data::Empty));

            if !ticker.is_empty() && volume > 0.0 {
                // Wolumen sprzedaży u brokera jest zawsze dodatni, odejmujemy go twardo.
                *holdings.entry(ticker).or_insert(0.0) -= volume.abs();
            }
        }
    }

    for (override_ticker, correct_vol) in overrides.iter() {
        if holdings.contains_key(*override_ticker) || *correct_vol > 0.0 {
            if *correct_vol == 0.0 { holdings.remove(*override_ticker); } else { holdings.insert(override_ticker.to_string(), *correct_vol); }
        }
    }

    holdings.retain(|_, v| *v > 0.0001);

    Some(AccountReport {
        account_id: account_id.to_string(),
        file: file_name.replace(".xlsx", ""),
        currency: currency.to_string(),
        deposits: (net_funding * 100.0).round() / 100.0,
        net_cash_flow: if net_cash_flow.abs() < 0.01 { 0.0 } else { (net_cash_flow * 100.0).round() / 100.0 },
        holdings,
    })
}

fn find_col_idx(header_row: &[Data], col_name: &str) -> Option<usize> {
    header_row.iter().position(|c| {
        if let Data::String(s) = c { s.to_lowercase().contains(&col_name.to_lowercase()) } else { false }
    })
}