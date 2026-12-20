# Log zapytań API

Log zapytań API rejestruje metadane operacyjne każdego żądania HTTP
obsłużonego przez `api-server`: kto pytał (uwierzytelniony użytkownik), o jaki
endpoint i metodę, z jakim statusem, czasem odpowiedzi i rozmiarem. Tabela
`api_request_log` (migracja `0053`) służy do diagnostyki błędów, analizy
ruchu i wyjaśniania incydentów; **nie jest** dziennikiem audytu zmian
administracyjnych (ten opisuje [admin-audit.md](admin-audit.md)) i nie
zastępuje logów aplikacyjnych.

## Co jest zapisywane

Middleware `request_log_middleware` jest zamontowany jako najbardziej
zewnętrzna warstwa całego routera API, więc obejmuje także `/health`,
`/ready`, publiczny `POST /api/v1/auth/login`, publiczny Atom feed
`/api/v1/feeds/watchdogs/{token}.atom`, odpowiedzi `401` z `require_auth` oraz
`403` z `require_admin`/CSRF. Dla każdego żądania (jeśli log jest włączony)
powstaje jeden wiersz:

| Kolumna | Typ | Znaczenie |
| --- | --- | --- |
| `id` | `bigserial` | klucz główny |
| `created_at` | `timestamptz NOT NULL DEFAULT now()` | czas zakończenia żądania |
| `user_id` | `uuid` | uwierzytelniony aktor (`REFERENCES users(id) ON DELETE SET NULL`) |
| `username` | `text` | historyczna nazwa aktora w chwili żądania |
| `method` | `varchar(8) NOT NULL` | `GET`, `POST`, `PUT`, `PATCH`, `DELETE`, `HEAD` lub `OPTIONS` |
| `route` | `text NOT NULL` | znormalizowana ścieżka, 1–300 znaków |
| `query` | `text` | zredagowany i zdekodowany query string, ≤ 1000 znaków |
| `query_keys` | `text[] NOT NULL DEFAULT '{}'` | posortowane unikalne nazwy kluczy, każda przycięta do 100 znaków, maks. 30 |
| `status` | `smallint NOT NULL` | status HTTP odpowiedzi, 100–599 |
| `duration_ms` | `integer NOT NULL` | czas obsługi żądania w ms, ≥ 0 |
| `response_bytes` | `bigint` | wartość nagłówka `Content-Length`, jeśli obecna i ≥ 0 |
| `source_ip` | `inet` | zaufany adres klienta (ostatni niepusty hop `X-Forwarded-For` albo adres połączenia) |
| `user_agent` | `text` | `User-Agent` przycięty do 300 znaków |

Indeksy: `(created_at DESC, id DESC)` dla listy, `(user_id, created_at DESC)`
dla filtru użytkownika, `(route, created_at DESC)` dla filtru endpointu i
`(status, created_at DESC)` dla filtru statusu.

Aktor jest przekazywany przez `RequestLogContext` (współdzielony
`Arc<Mutex<Option<ActorInfo>>>`) wypełniany przez `require_auth` dopiero po
udanej autoryzacji sesji, przed wywołaniem handlera. Dzięki temu żądania bez
sesji (`401`) mają `user_id`/`username = NULL`, a odmowy `403` z guardu
administratora są zapisywane z aktorem — bez zmiany zachowania auth, CSRF ani
`require_admin`.

## Normalizacja i redakcja

- **Ścieżka (`route`):** segmenty UUID, czysto liczbowe, `uke:...` i
  `cell:...` są zastępowane przez `:id` (te same reguły co dziennik audytu).
  Token publicznego feedu w
  `/api/v1/feeds/watchdogs/<token>.atom` jest zawsze maskowany do
  `/api/v1/feeds/watchdogs/[redacted].atom`. Wynik jest przycinany do 300
  znaków w granicach znaków UTF-8.
- **Query (`query`):** pary są parsowane i dekodowane (percent-encoding,
  `+`); wartości kluczy wrażliwych stają się `[redacted]`. Klucz jest
  wrażliwy, gdy po sprowadzeniu do małych liter zawiera `token`, `secret`,
  `password`, `passcode`, `key`, `auth`, `csrf` lub `code`, albo równa się
  `api_key`. Pozostałe wartości są zachowane w postaci zdekodowanej, pary
  łączone są przez `&`, a wynik przycinany jest do 1000 znaków. Puste query
  daje `query = NULL` i pustą tablicę `query_keys`.
- **`query_keys`:** posortowane leksykograficznie, unikalne nazwy kluczy
  (maks. 30); każda nazwa klucza jest przycinana do 100 znaków przed
  deduplikacją i renderowaniem par `klucz=wartość`; nigdy nie zawierają
  wartości.
- **`User-Agent`:** maksymalnie pierwsze 300 znaków; brak nagłówka daje
  `NULL`.
- **Czego nigdy nie logujemy:** ciał żądań i odpowiedzi, ciasteczek,
  nagłówków `Authorization`, `Cookie`, `x-csrf-token`, surowych tokenów feedu,
  surowych wartości wrażliwych kluczy query, pełnego URI z tokenem ani
  pozostałych nagłówków. Middleware nie czyta body; logowanie nie może zmienić
  statusu ani treści odpowiedzi. Przykład: `POST /api/v1/auth/login` z hasłem w
  body zapisuje tylko metodę, ścieżkę, status i metadane — nigdy hasła ani
  nazwy użytkownika z body.

## Zapis asynchroniczny i kolejka

Middleware wysyła wpis przez `try_send` do ograniczonego kanału
`RequestLogHandle` (nigdy nie czeka na bazę). Writer
`run_request_log_writer` odbiera wpisy i wstawia je partiami do 100 wierszy
lub co 500 ms, używając jawnych kolumn. Pełna kolejka powoduje odrzucenie
wpisu i zwiększenie licznika `dropped` oraz okresowe ostrzeżenie w logach
(najwyżej raz na ~60 s na uchwyt), ale żądanie kończy się normalnie. Błąd
bazy danych odrzuca tylko nieudaną partię i jest logowany bez danych wpisów;
writer kontynuuje pracę i nie wpada w pętlę ponowień. Zamknięcie kanału
opróżnia pozostałe wpisy i kończy zadanie. Testy jednostkowe i integracyjne
korzystające z `AppState::for_test*` domyślnie dostają wyłączony uchwyt
(no-op), więc nie wymagają bazy ani zadania w tle.

## Retencja i konfiguracja

Domyślna retencja to **30 dni**. Pruner `run_request_log_pruner` startuje od
razu po uruchomieniu API i powtarza przebieg co **6 godzin**. W jednym
przebiegu usuwa wiersze starsze niż `now() - make_interval(days =>
retention_days)` partiami po **10 000** wierszy (maksymalnie 100 partii, czyli
do 1 000 000 wierszy na przebieg), sortując po `id`. Błąd jest logowany bez
danych wierszy i ponawiany przy następnym przebiegu za 6 godzin. W teście
`prune_request_log_once` przyjmuje wstrzyknięty czas `now`, co pozwala
deterministycznie sprawdzić granice i clamp retencji.

Zmienne środowiskowe API:

| Zmienna | Domyślna | Zakres / uwagi |
| --- | --- | --- |
| `API_REQUEST_LOG_ENABLED` | `true` | `from_env` włącza log w produkcji i rozwoju; `false` wyłącza middleware, writer i pruner całkowicie. `ApiConfig::for_test()` ma `false`, testy logu jawnie włączają uchwyt. |
| `API_REQUEST_LOG_RETENTION_DAYS` | `30` | clamp `1..=365` |
| `API_REQUEST_LOG_QUEUE_CAPACITY` | `1024` | clamp `64..=16384` |

Wpływ na dysk: jeden wiersz to typowo kilkaset bajtów plus indeksy; przy
ruchu setek tysięcy żądań dziennie warto zmniejszyć retencję lub wyłączyć log
(`API_REQUEST_LOG_ENABLED=false`), jeśli przestrzeń dyskowa jest ograniczona.
Pruner utrzymuje rozmiar w granicach konfiguracji; po zmianie retencji nowe
wiersze są usuwane przy najbliższym przebiegu. Wyłączenie logu nie usuwa
istniejących wierszy — można je wyczyścić ręcznie jako rola właściciela lub
poczekać na pruner po ponownym włączeniu.

## Uprawnienia i dostęp

- `rf_api`: `SELECT`, `INSERT`, `DELETE` na `api_request_log` (zapis, odczyt
  administracyjny i retencja), **bez `UPDATE`** i **bez `TRUNCATE`**;
  `USAGE`/`SELECT` na sekwencji `api_request_log_id_seq`.
- `rf_backup`: `SELECT` (dump/backup).
- `rf_watchdog`, `rf_ingestor`, `rf_live`, `rf_maint`, `rf_bts_matcher` oraz
  `PUBLIC`: jawna odmowa na tabeli i sekwencji.

`scripts/bootstrap-db-roles.sh` sprowadza tę macierz po migracjach;
`scripts/check-db-roles.sh` egzekwuje brak `UPDATE`/`TRUNCATE` dla `rf_api`,
`SELECT` dla `rf_backup` oraz odmowy pozostałych ról i `PUBLIC`.

Odczyt logu i eksport są **tylko dla administratorów**: `GET
/api/v1/admin/request-log` (lista z filtrami i paginacją) oraz eksport
`GET /api/v1/admin/request-log/export?format=csv|json`; zwykły użytkownik
otrzymuje `403`, brak sesji `401`. Panel `/admin/request-log` w UI prezentuje
listę i szczegóły wpisów oraz pozwala pobrać eksport CSV/JSON. Eksport
zawiera wyłącznie te same zredagowane kolumny i podlega takim samym filtrom
oraz limitowi wierszy; nie zawiera ciał żądań ani sekretów.

Lista zwraca `Page<RequestLogEntry>` posortowane po `created_at DESC, id DESC`
z `limit` clampowanym do `1..=200` (domyślnie 50) i `offset >= 0`. Filtry:

- `username` — dokładne dopasowanie bez względu na wielkość liter
  (`lower(username) = lower($)`), po przycięciu, maks. 128 znaków; puste
  oznacza brak filtru.
- `method` — dokładna wartość z listy `GET`, `POST`, `PUT`, `PATCH`,
  `DELETE`, `HEAD`, `OPTIONS` (wielkość liter ma znaczenie); inna wartość
  daje `400`.
- `route` — podciąg bez względu na wielkość liter (`ILIKE`) z escapowaniem
  `%`, `_` i `\`, maks. 120 znaków; puste oznacza brak filtru.
- `status` — liczba całkowita `100..=599`; inna wartość daje `400`.
- `from`/`to` — znaczniki RFC3339, zakres domknięty (`created_at >= from`,
  `created_at <= to`), wymagane `from <= to`; błędny format lub odwrócony
  zakres daje `400`.

Eksport wymaga `format=csv` albo `format=json` (brak/inna wartość → `400`) i
przyjmuje `limit` z zakresu `1..=50000` (domyślnie `10 000`; `0`, wartość
powyżej 50 000 lub nienumeryczna → `400`). Truncacja jest wykrywana przez
pobranie `limit + 1` wierszy. JSON ma postać
`{generated_at, filters, row_count, limit, truncated, items}`, gdzie `filters`
zawsze zawiera klucze `username`, `method`, `route`, `status`, `from`, `to`
(wartości `null`, gdy filtr nie został podany). CSV ma nagłówek
`id,created_at,username,method,route,query,query_keys,status,duration_ms,response_bytes,source_ip,user_agent`,
pola cytowane zgodnie z RFC 4180 przez `export::csv_field`, `query_keys`
połączone znakiem `|`, a wartości `NULL` są pustymi polami. Odpowiedź niesie
`Content-Type` (`text/csv; charset=utf-8` lub `application/json`),
`Content-Disposition: attachment; filename="rf-request-log-YYYYMMDD.<ext>"`,
`Cache-Control: no-store`, `X-Content-Type-Options: nosniff` oraz
`X-Export-Truncated: true|false`. Odczyt listy i eksportu nie tworzy wpisów w
dzienniku audytu (GET nie jest audytowany).

## RODO i minimalizacja danych

Log zapytań jest minimalizowany do metadanych niezbędnych do diagnostyki i
bezpieczeństwa działania usługi: identyfikator/nazwa użytkownika, adres IP,
`User-Agent`, endpoint, metoda, zredagowane query, status, czas i rozmiar.
Nie zapisujemy ciał, ciasteczek, haseł, tokenów sesji/feedu ani innych
sekretów. Dane mają ograniczony okres przechowywania (domyślnie 30 dni,
maksymalnie 365) i są dostępne wyłącznie administratorom; użytkownik może
pytać o swoje wpisy drogą kontaktową wskazaną w polityce prywatności
serwisu. Przy zmianie polityki retencji lub zakresu logowania zaktualizuj ten
runbook, testy redakcji oraz opis w sekcji About/RODO.
