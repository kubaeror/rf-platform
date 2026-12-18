# Metryki Prometheus i alerty

`api-server` udostępnia `GET /metrics` w formacie Prometheus text exposition
0.0.4 oraz przykładowe reguły alertów w
[`deploy/prometheus/alerts.yml`](../../deploy/prometheus/alerts.yml). Endpoint
jest zamontowany na publicznym routerze (poza sesją i CSRF), ale jest
**fail-closed**: wymaga skonfigurowanego tokenu bearer i zwraca `404`, gdy
metryki są wyłączone albo token jest pusty. Nie należy wystawiać `/metrics` do
publicznego internetu — scrape powinien działać w wewnętrznej sieci
Coolify/Docker.

## Konfiguracja i bezpieczeństwo

| Zmienna | Domyślna | Znaczenie |
| --- | --- | --- |
| `METRICS_ENABLED` | `true` | Włącza `/metrics`, middleware HTTP i zadanie odświeżające gauge. `false` wyłącza wszystko (endpoint zwraca `404`, middleware jest no-op). |
| `METRICS_BEARER_TOKEN` | brak | Niepusty token wymagany w nagłówku `Authorization: Bearer <token>`. Brak/pusta wartość lub same białe znaki → `/metrics` zwraca `404` (API nadal startuje). Wartość jest sekretem, jest redagowana w `Debug` i nigdy nie trafia do logów ani treści odpowiedzi. Zalecane co najmniej 32 losowe bajty (np. `openssl rand -hex 32`). |

Zachowanie `GET /metrics`:

- `METRICS_ENABLED=false` lub brak/pusty `METRICS_BEARER_TOKEN` → `404` bez
  treści metryk.
- brak nagłówka, zły schemat, zły token lub token o innej długości → `401` z
  `WWW-Authenticate: Bearer realm="metrics"`; porównanie tokenu jest
  stałoczasowe, a token nigdy nie pojawia się w logach ani odpowiedzi.
- poprawny `Authorization: Bearer <token>` → `200`,
  `Content-Type: text/plain; version=0.0.4; charset=utf-8`,
  `Cache-Control: no-store`, treść Prometheus text format. Schemat `bearer`
  jest bez rozróżniania wielkości liter, a wielokrotne spacje między schematem
  i tokenem są akceptowane zgodnie z RFC 7235; token o innej długości również
  przechodzi przez stałoczasowe porównanie.
- tylko `GET`; `POST`, `HEAD` i inne metody → `405` z `Allow: GET` (bez treści
  metryk).

Token jest jedynym zabezpieczeniem endpointu (brak sesji/CSRF). Trzymaj go w
Coolify jako sekret (albo w pliku `credentials_file` o prawach `0600` dla
użytkownika Prometheus); nigdy nie commituj wartości do repo ani nie wpisuj jej
do `prometheus.yml`. Rotacja: wygeneruj nowy token, ustaw `METRICS_BEARER_TOKEN`
w Coolify i zaktualizuj plik sekretu Prometheus, następnie zrestartuj/zredeployuj
API i przeładuj Prometheus. Po zmianie starego tokenu nie da się użyć (401);
możliwy jest krótki okres 401 między zmianą po stronie API i Prometheus.

## Konfiguracja scrape

Przykładowy wpis dla wewnętrznego adresu usługi API w Coolify/Docker
(`rf-api:8080`); nie commituj tokenu — użyj pliku sekretu:

```yaml
scrape_configs:
  - job_name: rf-api
    metrics_path: /metrics
    scheme: http
    static_configs:
      - targets: ["rf-api:8080"] # wewnętrzna nazwa usługi; nie publiczna domena
    authorization:
      type: Bearer
      credentials_file: /etc/prometheus/secrets/rf-api-metrics-token
```

Plik `rf-api-metrics-token` zawiera wyłącznie sam token (bez prefiksu
`Bearer`) i powinien mieć uprawnienia `0600`. Jeśli Prometheus scrapuje API
przez HTTPS w sieci wewnętrznej, ustaw `scheme: https` i odpowiednie
`tls_config`. Interwał scrape może wynosić np. 15–30 s; gauge mają cache 15 s,
więc częstszy scrape nie zwiększa obciążenia bazy. Jeżeli API ma publiczny
proxy, zablokuj `/metrics` na proxy (fail-closed jest drugą linią obrony, ale
endpoint nie powinien być publicznie routowany).

## Metryki

Wszystkie metryki mają niską kardynalność i nie zawierają identyfikatorów
użytkowników, adresów IP, query stringów, ciał ani nagłówków.

| Metryka | Typ / etykiety | Znaczenie |
| --- | --- | --- |
| `rf_http_requests_total` | counter; `method`, `route`, `status` | Liczba odpowiedzi HTTP. `status` to dokładny kod (`200`, `401`, `403`, `404`, `500`, …), więc `4xx`/`5xx` są rozdzielone. `method` należy do listy `GET`/`POST`/`PUT`/`PATCH`/`DELETE`/`HEAD`/`OPTIONS`, inne → `OTHER`. `route` jest znormalizowaną ścieżką współdzieloną z logiem żądań. `/metrics` nie liczy własnych scrape'ów. |
| `rf_http_request_duration_seconds_bucket{method,route,le}` + `_sum`/`_count` | histogram | Czas obsługi odpowiedzi HTTP (wszystkie żądania poza `/metrics`). Buckety: `0.05`, `0.1`, `0.25`, `0.5`, `1`, `2.5`, `5`, `10` sekund oraz `+Inf`. |
| `rf_request_log_dropped_total` | counter bez etykiet | Łączna liczba wpisów odrzuconych przez pełną/zamkniętą kolejkę `RequestLogHandle` (licznik rośnie monotonicznie do restartu procesu, eksportowany jako typ `counter`); aktualizowany przy scrape i odświeżaniu gauge. |
| `rf_sources_enabled_total` | gauge bez etykiet | Liczba źródeł w `source_catalog` z `enabled = true` i `license_status = 'approved'` — ta sama bramka co `/api/v1/admin/slo` (sekcja źródeł). |
| `rf_sources_stale_total` | gauge bez etykiet | Liczba źródeł z powyższej bramki w stanie `STALE` wg reguł SLO (`last_attempt_at` ustawione, brak `last_success_at` albo wiek przekracza `COALESCE(source_freshness.stale_after_secs, source_catalog.stale_after_secs, 2592000)`); `UNTRIED` nie jest liczony jako stale. |
| `rf_workers_total` | gauge; `state` = `healthy`/`unhealthy`/`unknown`/`never_run` | Liczba pracowników z tej samej oceny zdrowia co `/api/v1/admin/workers` i `/api/v1/admin/slo`. Zawsze emitowane są cztery stany (także z wartością `0`), o ile zapytanie się powiodło. |
| `rf_ingest_runs_24h` | gauge; `status` = `RUNNING`/`SUCCEEDED`/`FAILED` | Liczba przebiegów `ingest_runs` rozpoczętych w ostatnich 24 godzinach, pogrupowana po statusie. |
| `rf_alert_events_pending_total` | gauge bez etykiet | Liczba wierszy `alert_events` ze statusem `PENDING`. |
| `rf_backup_last_success_timestamp_seconds` | gauge; `kind` = `POSTGIS`/`SEAWEEDFS` | Znacznik czasu (sekundy epoki) ostatniego udanego backupu danego rodzaju z tabeli `backup_runs` (migracja 0057; tylko wiersze `SUCCESS` z `finished_at`, najnowszy wygrywa). Gdy dla rodzaju nie ma jeszcze żadnego `SUCCESS`, gauge jest emitowany z wartością `0`, więc reguła `time() - timestamp > 93600` (26 h) obejmuje także backup, który nigdy się nie udał. Próg alertu: 26 h = `93600` s (24 h RPO + 2 h tolerancji). |

### Normalizacja i kardynalność

`route` używa tej samej funkcji `request_log::normalize_route` co log żądań:
segmenty UUID, czysto liczbowe, `uke:...` i `cell:...` stają się `:id`, token
publicznego feedu w `/api/v1/feeds/watchdogs/<token>.atom` jest maskowany do
`/api/v1/feeds/watchdogs/[redacted].atom`, a ścieżka jest przycinana do 300
znaków. Query string nie trafia do etykiety ani do treści metryk.

Liczba różnych etykiet `route` jest ograniczona do **200** na proces
(`MAX_ROUTE_LABELS`); kolejne nieznane ścieżki (np. losowe URL-e 404) trafiają
do `route="other"`, więc nie tworzą nieograniczonej serii. `/metrics` jest
wyłączone z metryk HTTP, żeby scrape nie zmieniał własnych liczników ani
histogramu.

## Odświeżanie gauge i błędy

- Zadanie w tle (`spawn_gauge_updater`) startuje przy starcie API i odświeża
  gauge co 60 s (`GAUGE_REFRESH_INTERVAL`), od razu po pierwszym ticku.
- Handler `/metrics` dodatkowo odświeża gauge na żądanie, jeśli cache ma co
  najmniej 15 s (`GAUGE_CACHE_TTL`); wywołanie jest ograniczone timeoutem 2 s
  (`GAUGE_REFRESH_TIMEOUT`), żeby niedostępna baza nie blokowała scrape'a.
- Każde zapytanie gauge jest tylko do odczytu (istniejące uprawnienia
  `rf_api`, w tym `SELECT` na `backup_runs` z migracji 0057). Błąd zapytania
  jest logowany przez `tracing::error!` bez danych wrażliwych; pozostałe
  metryki i HTTP nadal są renderowane, a `/metrics` zwraca `200` z tym, co jest
  dostępne. Awarie zbierania gauge nie zwracają `500` i nie zatrzymują procesu
  ani zadania w tle.
- Gdy baza jest niedostępna, nieudane próby odświeżenia też są cache'owane na
  15 s, więc kolejne scrape'y nie powtarzają natychmiast serii błędnych zapytań.

## Alerty

Reguły w `deploy/prometheus/alerts.yml` obejmują:

- `RfApiHigh5xxRatio` — udział `5xx` w `rf_http_requests_total` > 5% przez 5 min,
- `RfApiHighP95Latency` — p95 z histogramu > 2 s przez 5 min,
- `RfApiMetricsTargetDown` (`up{job="rf-api"} == 0`) oraz
  `RfApiMetricsScrapeMissing` (`absent(up{job="rf-api"})`) — brak scrape'a /
  brak celu,
- `RfSourcesStale` — `rf_sources_stale_total > 0` przez 15 min,
- `RfWorkersUnhealthy` — `rf_workers_total{state="unhealthy"} > 0`,
- `RfRequestLogDrops` — wzrost `rf_request_log_dropped_total` w 5 min > 0,
- `RfBackupLastSuccessStale` — `time() - max by (kind)
  (rf_backup_last_success_timestamp_seconds) > 93600` (26 h) przez 10 min.
  Gdy API poprawnie odpytuje `backup_runs`, brak jakiegokolwiek udanego
  backupu danego rodzaju jest raportowany jako `0` i również uruchamia alert.
  Jeżeli seria jest w ogóle nieobecna (np. target nie był jeszcze scrapowany
  albo pierwszy scrape nie połączył się z bazą), `max by (kind)` nie zwróci
  próbek dla tego rodzaju i ta reguła nie zadziała — dlatego paruj ją z
  `RfApiMetricsTargetDown`/`RfApiMetricsScrapeMissing` oraz zewnętrznym
  dead-man switchem Healthchecks (osobny `BACKUP_HEALTHCHECK_URL` per job).
  Po wcześniejszym wyemitowaniu serii nieudane odświeżenie gauge zostawia
  ostatni znacznik czasu, więc wiek nadal rośnie i alert może się pojawić.

Dodaj plik do `rule_files:` w `prometheus.yml` i sprawdź składnię:

```bash
promtool check rules deploy/prometheus/alerts.yml
```

Reguły zakładają `job="rf-api"` (zgodnie z przykładową konfiguracją scrape);
jeśli używasz innej nazwy joba, dostosuj selektory.

## Wyłączenie

Aby całkowicie wyłączyć metryki, ustaw `METRICS_ENABLED=false` i zrestartuj
API: `/metrics` zwróci `404`, middleware HTTP będzie no-op, a rejestr i zadanie
odświeżające gauge nie będą uruchamiane. Usuń wtedy target z Prometheus.
Alternatywnie samo usunięcie/wyzerowanie `METRICS_BEARER_TOKEN` daje `404` bez
błędu startu (API wypisuje ostrzeżenie bez wartości tokenu). Lokalnie w
`ApiConfig::for_test*` metryki są domyślnie wyłączone, więc testy nie wymagają
tokenu ani rejestratora.
