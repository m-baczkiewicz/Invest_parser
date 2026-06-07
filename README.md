# Invest Parser v2

Zaawansowany, skonteneryzowany potok ETL (Extract, Transform, Load) oraz panel analityczny (dashboard) do przetwarzania raportów finansowych z platformy X-Trade Brokers. System precyzyjnie oblicza rynkową wartość wielowalutowego portfela inwestycyjnego w czasie rzeczywistym, opierając się na rygorystycznej analizie surowych plików Excel oraz współbieżnym pobieraniu aktualnych notowań giełdowych.

## 🏗 Architektura

System został podzielony na dwie niezależne warstwy oparte o architekturę Client-Server:

1. **Backend (Rust / Axum / Tokio):** Szybki, asynchroniczny serwer API. Parsuje binarne pliki `.xlsx` (za pomocą biblioteki `calamine`). Implementuje rygorystyczne algorytmy czyszczące ciągi znaków, aby ominąć zlokalizowane anomalie formatowania Excela (np. ujemne kwoty w nawiasach księgowych, twarde spacje). Odtwarza stan posiadania z historii transakcji i współbieżnie pobiera wyceny rynkowe na żywo za pośrednictwem Yahoo Finance API (v8).
2. **Frontend (Vanilla JS):** Lekka aplikacja webowa (SPA - Single Page Application). Konsumuje ustandaryzowane dane JSON z backendu, pobiera w czasie rzeczywistym aktualne kursy walut z API NBP (w tym USD, EUR, SEK, DKK) i generuje responsywne wizualizacje alokacji kapitału oraz zysku netto za pomocą `Chart.js` oraz `Tailwind CSS`.

## 🚀 Jak uruchomić projekt (Quick Start)

### Wymagania wstępne
* Zainstalowany i uruchomiony **Docker Desktop** (upewnij się, że w zasobniku systemowym widnieje status *Engine running*).
* Surowe raporty Excel pobrane z XTB (arkusze `Cash Operations` oraz `Closed Positions`) umieszczone w folderach nazwanych identyfikatorami Twoich kont.

### Krok 1: Uruchomienie Serwera API (Backend)
Otwórz terminal (np. PowerShell), przejdź do głównego katalogu projektu i uruchom kontener Rusta. Poniższa komenda zmapuje porty, automatycznie skompiluje kod źródłowy i uruchomi serwer:

```bash
PS C:\Windows> cd C:\Users\----\Desktop\invest_parser
docker run --rm -p 8080:8080 -v ${PWD}:/app -w /app rust:latest cargo run
```

*Uwaga: Pierwsza kompilacja zajmie kilkadziesiąt sekund z uwagi na pobieranie asynchronicznych bibliotek sieciowych i kryptograficznych.*

### Krok 2: Uruchomienie Interfejsu (Frontend)
Zaczekaj, aż w terminalu pojawi się komunikat o pomyślnym pobraniu wycen oraz informacja:
`Serwer API nasłuchuje na http://localhost:8080/api/portfolio`

Po pojawieniu się tego logu po prostu kliknij dwukrotnie plik **`dashboard.html`**. Otworzy się on w Twojej domyślnej przeglądarce i automatycznie połączy z lokalnym środowiskiem Docker. (Użyj `Ctrl + F5` w przeglądarce, aby twardo odświeżyć dane po ewentualnych zmianach w arkuszach).

## ⚙️ Kluczowe rozwiązania technologiczne

* **Corporate Actions Ledger (Tabela Korekt):** Wbudowany słownik `overrides` w kodzie Rusta pozwala na ręczne zarządzanie anomaliami operacji korporacyjnych. Jeśli spółka przechodzi fuzję, wycofanie z giełdy lub *reverse split*, XTB wyksięgowuje ją w tle bez adekwatnego wpisu `CLOSE BUY`. Tabela ta zapobiega tworzeniu się "akcji widmo" w portfelu.
* **Accounting Format Parser:** Rygorystyczny mikro-parser zaimplementowany do analizy kolumn numerycznych. Omija problemy z formatowaniem regionalnym eksportów polskiego Excela (tylu twarde spacje `\u{a0}`, pauzy typograficzne `\u{2212}` oraz ujemne kwoty ukryte w nawiasach).
* **Concurrent Oracle (Współbieżne API):** Silnik używa zadań `tokio::spawn` do asynchronicznego, jednoczesnego odpytywania API giełdowego o kilkadziesiąt aktywów. Zawiera mechanizmy ratunkowe (*Fallback*) z przypisanymi wycenami statycznymi dla niszowych tickerów z rynku NewConnect, których globalne rynki mogą nie indeksować.
