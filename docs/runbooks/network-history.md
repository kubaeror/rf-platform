# Historia, trendy i watchlisty sieciowe

Ten runbook opisuje snapshoty/zmiany/trendy i watchlisty Wave 7: tabele
`network_entity_snapshots`, `network_change_events`, `network_trend_points`,
`network_watchlist`, worker DB-only `network-history-snapshot`, endpointy
`/api/infra/v1/network/changes`, `/api/v1/analytics/network/trends` i
`/api/infra/v1/network/watchlist`, alerty `NETWORK_CHANGE` przez istniejący
dispatcher watchdogów oraz zakładkę `/network?tab=history` (**Historia i
trendy**). Bieżące endpointy pozostają current-only; historia jest jawna
przez `from`/`to`. Brak `raw`/PII/współrzędnych dokładnych w historii.

## Worker `network-history-snapshot` (DB-only)

```bash
WORKER_SOURCE=network-history-snapshot DATABASE_URL="$OWNER_DATABASE_URL" \
  HISTORY_RETENTION_DAYS=730 worker-runtime run --once
```

- **DB-only:** `worker_catalog.source_key = NULL`, `fetch_mode='DATABASE'`,
  `needs_network=false`, zero HTTP, zero `fetch_cache`/`fetch_budget`
  (jawny wyjątek allowlisty `scripts/tests/check-worker-cache-policy.sh`).
  Nie wywołuje `load_policy`, nie zapisuje `source_freshness` ani
  `network_import_runs`; raportuje przez `worker_heartbeats` i `worker_runs`
  (interwał 86400 s, retry 3600 s). Nie modyfikuje innych tabel poza czterema
  tabelami historii/watchlisty i `alert_events` (przez istniejący dispatcher).
- **Retencja:** `HISTORY_RETENTION_DAYS` (env, domyślnie **730**, zakres
  1..365000; pusty/nieustawiony = 730, niepoprawny odrzucany). Cutoff =
  `now - retention_days`; usuwa `network_entity_snapshots` i
  `network_change_events` gdzie `snapshot_date < cutoff_date` oraz
  `network_trend_points` gdzie `period_date < cutoff_date AND fetched_at <
  cutoff_ts` (świeżo pobrane roczne punkty zostają). Idempotencja: ten sam
  dzień z niezmienionymi danymi daje `changed=0`; ponowny zapis tego samego
  snapshotu nie generuje duplikatów eventów (unique + `ON CONFLICT DO
  NOTHING`).
- **Bramka źródeł:** uwzględnia tylko `approved+enabled` (+ kompletne
  `consent_reference`/`consent_date` gdy `consent_required=true`). Źródła
  disabled/pending/bez zgody są pomijane w snapshotach, trendach, alertach
  outage/freshness; nie emitują zdarzeń dezaktywacji. Wiersze z `active=false`
  są snapshotowane (do wykrycia dezaktywacji); twardo usunięte wiersze nie
  generują fałszywej dezaktywacji.
- **Encje i `safe_state`:** typy `ROUTE` (`network_routes.id`), `LANDING`
  (`network_landing_points.id`), `FACILITY` (`network_facilities.id`), `IXP`
  (`network_ixps.id`), `MEMBER` (syntetyczny `member_entity_id` = pierwsze 8
  bajtów big-endian signed i64 z `sha256("member|{ixp_id}|{operator_id}")`),
  `CITY` (`network_cities.id`), `OPERATOR` (`network_operators.id`),
  `COVERAGE_UNIT` (`network_coverage_units.id`), `ASN` (`network_asns.id`).
  `change_events.entity_key = entity_id::text` (dla wszystkich typów).
  Allowlistowane pola: identyfikatory, nazwy, statusy, liczby/pojemności/
  światłowody/długości/RFS/prefiksy, owners, `location_precision`,
  `scope`, `info_traffic`/`info_scope`/`info_types`/`info_prefixes4`/`6`,
  najnowsze statystyki pokrycia (technology/metric/value/unit/period_date/
  geography_type/level). Obiekty z lokalizacją zapisują tylko
  `location_precision` + `has_location` (bez lat/lon/geom). Brak raw/contact/
  PII/adresów/współrzędnych.
- **Zmiany:** `CREATED` (brak poprzedniego snapshotu: `before={}`, `after`
  pełny stan), `DEACTIVATED` (active true→false), `REACTIVATED` (false→true),
  `UPDATED` (różne pola: `before`/`after` tylko zmienione pola,
  `changed_fields` posortowane), brak zmian = brak eventu. `changed_fields`
  zawiera `active`, jeśli się zmieniło. Unikalność:
  `(entity_type,entity_id,source_key,snapshot_date,change_kind)`.
- **Trendy (13 metryk):**

| Metryka | Encja (`entity_type` / `entity_key`) | Jednostka | Okres / uwagi |
| --- | --- | --- | --- |
| `declared_ixp_speed_mbps` | `IXP`/`CITY` — decimal id | `Mbps` | alert: Gb/s w UI; suma aktywnych gated members |
| `operational_ixp_speed_mbps` | `IXP`/`CITY` — decimal id | `Mbps` | jak wyżej |
| `declared_ixp_port_count` | `IXP`/`CITY` — decimal id | `count` | liczba portów |
| `routes_active` | `SOURCE`/source key | `count` | aktywna trasa per źródło |
| `landings_active` | `COUNTRY`/ISO2 | `count` | aktywne landingi EUROPE |
| `landings_external` | `COUNTRY`/ISO2 (external_country) | `count` | aktywne landingi EXTERNAL |
| `coverage_gigabit_pct` | `COVERAGE`/ISO2 | `percent_median_units` | mediana LAU dla GIGABIT |
| `coverage_5g_pct` | `COVERAGE`/ISO2 | `percent_median_units` | mediana LAU dla 5G |
| `coverage_ftth_pct` | `COVERAGE`/ISO2 | `percent_median_units` | mediana LAU dla FTTH |
| `country_bandwidth_mbps` | `COUNTRY`/ISO2 | `Mbps` | najnowszy rok IT.NET.BNDW, `period_date=YYYY-01-01` |
| `country_bandwidth_bps_per_user` | `COUNTRY`/ISO2 | `bps_per_user` | najnowszy rok IT.NET.BNDW.PC |
| `measured_median_download_mbps` | `COUNTRY`/ISO2 | `Mbps` | mediana (`percentile_cont(0.5)`) na najnowszym `period_end` |
| `measured_median_latency_ms` | `COUNTRY`/ISO2 | `ms` | mediana na najnowszym `period_end` |

  Pokrycie: najpierw najnowszy `period_date` per kraj/źródło/technologia,
  potem **jedna wartość na jednostkę LAU** z priorytetem geografii
  `PREMISES > OUTDOOR > INDOOR` (bez podwójnego liczenia), a dopiero potem
  nieważona mediana LAU (`COVERAGE_PCT`, `percent_median_units`); brak LAU =
  brak punktu. Bez danych nie powstaje punkt (nie fabrykujemy 0).
- **Limity (twarde capy, ciche obcięcie):** stałe `MAX_*` na górze
  `worker-runtime/src/network_history.rs` są twardymi górnymi granicami:
  nadmiarowe wiersze są po cichu obcinane/ignorowane (z deterministyczną
  kolejnością), a run kończy się sukcesem — przy przekroczeniu capa snapshoty,
  trendy lub alerty mogą być niekompletne bez błędu:
  - `MAX_SNAPSHOTS_PER_TYPE = 50 000` — wiersze encji danego typu ładowane do
    snapshotu,
  - `MAX_COVERAGE_STATS_PER_SNAPSHOT = 100 000` — wiersze statystyk pokrycia
    skanowane per snapshot,
  - `MAX_TREND_ROWS_PER_QUERY = 5 000` — wiersze per zapytanie źródła trendów,
  - `MAX_TREND_POINTS_PER_RUN = 20 000` — punkty trendów emitowane per run
    (`truncate` po deterministycznym sortowaniu),
  - `MAX_WATCHLIST_ROWS = 100 000` — aktywne wiersze watchlisty ładowane per
    run; nadmiarowe watchlisty są ignorowane,
  - `MAX_OUTAGE_ROWS = 50 000` — zdarzenia outage skanowane per run,
  - `MAX_STALE_SOURCES = 5 000` — źródła stale skanowane per run,
  - `MAX_ALERTS_PER_RUN = 50 000` — alerty wstawiane **per faza alertów**
    (zmiany, outage, freshness mają osobne liczniki); po osiągnięciu capa
    dalsze dopasowania w danej fazie są pomijane bez błędu, a dedupe
    `dedupe_key` nadal obowiązuje.
  Kolejność trendów jest deterministyczna
  `(entity_type,metric,entity_key,period_date,source_key)`.

### Watchlista i alerty `NETWORK_CHANGE`

- Tabela `network_watchlist`: `user_id` + `watchdog_id` (istniejący
  watchdog użytkownika), `entity_type` ∈ `CITY|COUNTRY|IXP|ROUTE|SOURCE|ASN`,
  `entity_key` (kanoniczny, niżej), `change_filter` ∈
  `ANY|ROUTE_CHANGED|CAPACITY_CHANGED|COVERAGE_CHANGED|OUTAGE|FRESHNESS_STALE`,
  `active`. Worker ładuje tylko aktywne wiersze, gdzie
  `watchlist.user_id = watchdogs.user_id` (zły właściciel jest pomijany —
  brak alertu dla cudzego watchdoga).
- **Alerty** wstawiane do istniejącego `alert_events`:
  `event_type='NETWORK_CHANGE'`, `entity_type='NETWORK'`,
  `status='PENDING'`, `dedupe_key = lowercase hex sha256("{watchlist_id}|NETWORK_CHANGE|{entity_id}|{snapshot_date}")`,
  `ON CONFLICT (watchdog_id,dedupe_key) DO NOTHING`. Dalsza dostawa
  (quiet hours, digest, WebPush, SSE, dyspozytor) używa istniejącego
  mechanizmu. Tytuły/treści są bezpiecznymi polami tekstowymi po polsku
  (bez nazw źródeł/tytułów outage/raw). Payload change/outage/freshness
  zawiera wyłącznie bezpieczne identyfikatory i pola. `watchdogs.event_types`
  nie jest modyfikowane — dispatcher dostarcza `NETWORK_CHANGE` bez filtra.
- **Kanoniczne klucze `entity_key`:**

| `entity_type` | Kanoniczny `entity_key` | Dopasowanie |
| --- | --- | --- |
| `ROUTE` | decimal `network_routes.id` (tekst) | event `ROUTE` + ten sam `entity_key` |
| `CITY` | decimal `network_cities.id` (tekst, nie slug) | event `CITY` + ten sam klucz; outage `city_id` → aktywne gated miasto |
| `IXP` | decimal `network_ixps.id` | event `IXP` + klucz; outage `ixp_id` → aktywne gated IXP |
| `ASN` | decimal `network_asns.id` (**nie numer ASN**) | event `ASN` + klucz; outage `scope=ASN` mapuje `asn` → aktywne gated `network_asns.id` (brak wiersza → pominięte; brak fallbacku na numer ASN) |
| `COUNTRY` | ISO2 `country_code` (np. `PL`) | zmiany `COVERAGE_UNIT` mapowane przez `safe_state.country_code`; outage `COUNTRY`; `COVERAGE_CHANGED` tylko dla COUNTRY |
| `SOURCE` | `source_catalog.key` (np. `OONI`) | `FRESHNESS_STALE` (i `ANY`) |

- **Filtry:** `ANY` — wszystkie zdarzenia/outage/freshness dla mapowanej
  encji/klucza; `ROUTE_CHANGED` — dowolna zmiana `ROUTE`; `CAPACITY_CHANGED`
  — zdarzenia `ROUTE` inne niż `CREATED`, których `changed_fields` zawierają
  `capacity_gbps` lub `fiber_pairs`; `COVERAGE_CHANGED` — mapowane
  `COVERAGE_UNIT`; `OUTAGE` — aktywne gated `network_outage_events` z
  `created_at` w oknie `(cutoff, now]` (cutoff = ostatni OK `worker_runs`
  finish < now, fallback `now - 24h`); `FRESHNESS_STALE` — źródła
  approved+enabled+consent, dla których prawdziwy jest predykat platformy:
  `COALESCE(sf.stale,false) OR sf.last_success_at IS NULL OR
  last_success_at < now - make_interval(secs => COALESCE(sf.stale_after_secs,
  sc.stale_after_secs, 86400))`.
- **Pokrycie w watchliście:** alerty zmian pokrycia są **wyłącznie dla
  `COUNTRY`** (`entity_key=ISO2`). `COVERAGE_UNIT` ma `entity_key` =
  `network_coverage_units.id` w `/changes`, ale alerty `COVERAGE_CHANGED`/
  `ANY` dla `CITY` (unit_code lub city id) są celowo nieobsługiwane — LAU
  `unit_code` nie jest kanonicznym `network_cities.id`.
- **Identyfikatory alertów:** `entity_id` = `route:<id>`, `city:<id>`,
  `ixp:<id>`, `asn:<id>`, `coverage_unit:<id>`, `source:<key>`,
  `outage:<id>`. Outage payload może zawierać bezpieczne `asn_id`,
  `city_id`, `ixp_id`, `target_entity_type`, `target_entity_key`.

## API

Wspólne: sesja wymagana (401), `Cache-Control: no-store`, GET bez CSRF,
mutacje watchlisty wymagają CSRF (`X-CSRF-Token` = cookie `rf_csrf`; brak →
403 `forbidden`), błędy `{error:{code,message}}`. **`as_of` na endpointach
historii zwraca 400 z komunikatem** `as_of is not supported for history data; use from and to`.

| Metoda | Ścieżka | Zakres |
| --- | --- | --- |
| `GET` | `/api/infra/v1/network/changes` | `Page<NetworkChangeEventSummary>` (`items,total,limit,offset`). Filtry: `entity_type` (9 typów, uppercase), `entity_key` (opcjonalny, trim 1..128, bez `@`/control), `from`/`to` (ISO data lub RFC3339; domyślnie `to=now`, `from=to-90d`; `from<=to`; zakres **max 730 dni** — dokładne 730 dni dozwolone, 731 odrzucone; filtrowanie włączające po `snapshot_date`), `limit` 1–200 (domyślnie 50), `offset` ≥0. Sort `snapshot_date DESC, created_at DESC, id DESC`. `before`/`after` defensywnie sanityzowane (usuwane klucze PII/raw/współrzędnych/kontaktów/adresów/postcode/URL/sekretów; wartości z `@`/control/>512 znaków usuwane; głębokość ≤4, ≤100 elementów). |
| `GET` | `/api/v1/analytics/network/trends` | Filtry: `metric` (13 metryk, lowercase), `entity_type` ∈ `COUNTRY,CITY,IXP,ROUTE,SOURCE,COVERAGE`, `entity_key`, `from`/`to` (jak wyżej, max 730 dni). Odpowiedź: `generated_at,from,to,metrics,available,gated,notices`; seria: `metric,entity_type,entity_key,unit,points[{period_date,value}]` (seria jest kluczowana przez `(metric,entity_type,entity_key,unit)`; punkty w różnych jednostkach pozostają osobnymi seriami); dedupe po `(metric,entity_type,entity_key,unit,period_date)` z najnowszym `fetched_at DESC,id DESC` (partycja dedupe obejmuje `unit`); deterministyczny sort; **max 20 serii** i **max 730 punktów** (najnowsze, rosnąco). `available = !metrics.is_empty()`; `gated` = brak jakiegokolwiek aktywnego gated trendu. `notices` zawsze zawiera `Historia to snapshoty zagregowanych danych źródłowych — brak danych nie oznacza braku zmian; bieżące widoki pozostają current-only.`; dla serii pokrycia dodatkowo notę o nieważonej medianie LAU (`COVERAGE_PCT`, `percent_median_units`). |
| `GET` | `/api/infra/v1/network/watchlist` | Bezpośrednia tablica JSON (bez koperty `Page`) aktywnych wpisów bieżącego użytkownika, sort `created_at ASC, id ASC`, max 50 aktywnych. Item: `id,watchdog_id,entity_type,entity_key,change_filter,active,created_at,updated_at` (bez `user_id`/PII). |
| `POST` | `/api/infra/v1/network/watchlist` | CSRF. Body `{watchdog_id(uuid),entity_type,entity_key,change_filter}`. Walidacja 400; watchdog musi istnieć i należeć do tego samego użytkownika (inny/brak → **404**, brak obejścia admina); aktywny duplikat → **409** `conflict`; limit 50 aktywnych → **409** `conflict`; nieaktywny pasujący tuple jest reaktywowany; sukces → **201** item. Transakcja z blokadą wiersza użytkownika. |
| `DELETE` | `/api/infra/v1/network/watchlist/{id}` | CSRF. Soft-deaktywacja (`active=false`), **204 No Content**; brak/cudzy/nieaktywny → jednolicie **404 not_found**; id ≤0 → 400. Nie zapisuje innych tabel. |

**Granice czasu:** `from`/`to` przyjmują datę ISO `YYYY-MM-DD` lub RFC3339;
wartość date-only jest interpretowana jako 00:00 UTC, a mieszane granice
date-only/RFC3339 są porównywane jako instanty UTC. Zakres jest włączający i
może obejmować dokładnie 730 dni; 731 dni jest odrzucane (`from > to` również
zwraca 400).

**Kuracya a historia:** historia i trendy są oparte na snapshotach zapisanych
przez workera i nie stosują bieżących reguł kuracyjnych
(`SUPPRESS`/`MERGE`/`APPROXIMATE`); czytają source-gated snapshoty/trendy, a
kuracya dotyczy bieżących API/MVT/eksportu. `before`/`after` w `/changes` są
sanityzowane pod kątem PII/raw/współrzędnych/kontaktów, ale nie są
przepisywane przez reguły kuracyjne.

## UI `/network?tab=history` — „Historia i trendy”

- URL-owned parametry: `history_range` (`7d|30d|90d|1y|2y`, domyślnie
  `90d`, pomijany w URL gdy domyślny), `history_metric`,
  `history_entity_type`, `history_entity_key`, `history_from`,
  `history_to`. Zakresy: 7/30/90/365/**730** dni liczone od bieżącej daty
  UTC; własne `from`/`to` nadpisują preset (brakujące `to` = dziś, brakujące
  `from` = offset presetu od efektywnego `to`). Samotny `history_from`
  starszy niż 730 dni lub z przyszłości jest odrzucany (inline błąd,
  nieprawidłowy draft nie trafia do URL/zapytań); samotny `history_to` w
  zakresie jest poprawny; dokładny okres 730 dni (`2 lata`) jest akceptowany.
  Nieprawidłowe wartości trafiają do `invalidKeys` i są kanonikalizowane.
- UI: nagłówek „Historia i trendy”, widoczna stała nota historii, atrybucja
  źródeł (tylko zatwierdzone: PeeringDB, RouteViews, ITU DataHub, archiwum World Bank, ARCEP,
  Ofcom), kontrolki zakresu + własne daty z polską walidacją, filtry
  metryki/encji/klucza, **max 5 wykresów** (deterministycznie; przy >5
  widoczna nota „5 z N”), czysty SVG bez biblioteki chartów (`role="img"`,
  `aria-label`, `<title>`, tabela `<details>` z danymi), stan gated/
  `available=false`/błąd/retry/empty, tabela zmian z lokalnymi filtrami
  typu/klucza i paginacją `page` (50), bezpieczne ujawnianie `before`/`after`
  bez PII/raw. Daty na osi wykresu proporcjonalne do rzeczywistych
  `period_date`; pojedynczy punkt = tylko znacznik.
- **WatchlistPanel:** korzysta z istniejących watchdogów użytkownika
  (`useWatchdogs(false)`). Gdy brak kanału powiadomień wyświetla dokładny
  komunikat **`Brak kanału powiadomień — dodaj w Watchdogach`** z linkiem do
  `/watchdogs`. Typy encji `CITY|COUNTRY|IXP|ROUTE|SOURCE|ASN`; filtry jak
  w API; pokrycie `COVERAGE_CHANGED` tylko dla `COUNTRY` (dla innych typów
  przycisk zablokowany z polskim komunikatem — pokrycie dla CITY
  nieobsługiwane); limit 50 z komunikatem/409; dodawanie/usuwanie z CSRF i
  polskimi błędami 400/403/404/409. Kanoniczne klucze i podpowiedzi:
  `ROUTE/CITY/IXP/ASN` = dodatnie decimal id tabeli (bez zer wiodących),
  `COUNTRY` = ISO2, `SOURCE` = uppercase klucz źródła; bez `@`/control/
  >128 znaków.

## Testy i weryfikacja

```bash
(cd backend && sqlx migrate run)
./scripts/bootstrap-db-roles.sh && ./scripts/check-db-roles.sh

(cd backend && cargo test -p worker-runtime --test network_history)
(cd backend && cargo test -p worker-runtime --bin worker-runtime network_history)
set -a; . ./.env; set +a
(cd backend && cargo test -p worker-runtime --test network_history -- --ignored --test-threads=1)
(cd backend && cargo test -p api-server --test network_history_schema --test network_history_api --test network_history_gate -- --ignored)
(cd backend && cargo test -p api-server --lib network_history)
./scripts/tests/check-worker-cache-policy.sh
```

Frontend: `npx vitest run src/features/network/HistorySection.test.tsx
src/features/network/WatchlistPanel.test.tsx
src/features/network/TrendChart.test.tsx
src/features/network/networkSearch.test.ts`. Wszystkie fixture są syntetyczne
(brak prawdziwych zdarzeń/alertów). Worker nie pisze `source_freshness` ani
`network_import_runs`; nie dodawaj mu HTTP ani nowej migracji.
