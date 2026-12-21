# Polityka cache HTTP, budżetów i redakcji workerów

Ten runbook jest międzyprojektową checklistą dla każdego procesu, workera,
CLI lub ingestora, który wykonuje żądania HTTP po dane. Wspólny kontrakt
obejmuje `worker-runtime`, `live-workers`, `uke-ingestor`, `watchdog-bot`
(jawny wyjątek) oraz offline CLI. Egzekwuje go statyczny skrypt
[`scripts/tests/check-worker-cache-policy.sh`](../../scripts/tests/check-worker-cache-policy.sh)
razem z allowlistą wyjątków opisaną niżej.

## Schemat `fetch_cache` (migracja 0021)

Migracja [`0021_fetch_runtime.sql`](../../backend/migrations/0021_fetch_runtime.sql)
tworzy trzy tabele runtime: `fetch_cache`, `fetch_budget` i
`source_freshness`. **Nie dodajemy nowej migracji dla polityki cache HTTP** —
Wave 6 (T13–T16) ponownie używa `0021_fetch_runtime.sql` i istniejących tabel.
Migracja `0064_worker_runtime_fixes.sql` nie zmienia schematu cache: dodaje
status `SKIPPED` dla przebiegów pominiętych budżetowo oraz granty `rf_live`
do tych tabel (przebieg pominięty nie ustawia `last_error` i nie przesuwa
`last_success_at`).
`fetch_cache` jest wyłącznie cache'em **metadanych**:

| Kolumna | Znaczenie |
| --- | --- |
| `source_key` | Klucz z `source_catalog(key)` (FK, `ON DELETE CASCADE`); właściciel źródła. |
| `request_key` | Stabilny, zredagowany klucz pojedynczego żądania (PK razem z `source_key`). |
| `etag` | Walidator `ETag` z ostatniej odpowiedzi 200 (wysyłany jako `If-None-Match`). |
| `last_modified` | Walidator `Last-Modified` z ostatniej odpowiedzi 200 (wysyłany jako `If-Modified-Since`). |
| `content_sha256` | SHA-256 ciała odpowiedzi 200 (64 znaki hex); nigdy samo ciało. |
| `fetched_at` | Czas ostatniej próby/zapisu wiersza. |
| `expires_at` | Kolumna zarezerwowana; **nieużywana**, brak TTL i automatycznego wygasania. |
| `next_allowed_at` | Opcjonalna bramka ponownej próby po błędzie/rate-limicie per żądanie. |
| `status` | `OK`, `NOT_MODIFIED`, `RATE_LIMITED` albo `ERROR`. |

W `fetch_cache` **nie wolno przechowywać body, nagłówków z sekretami,
surowych URL-i z tokenami/query, presigned URL-i ani danych osobowych**.
Surowe bajty snapshotów żyją wyłącznie w S3 (`RawStore`, wyjątek polityki
przechowywania surowych danych), a odpowiedzi workerów trafiają wyłącznie do
ich docelowych tabel po parsowaniu i minimalizacji RODO.

## Semantyka `fetch-runtime`

- `conditional_headers(pool, source_key, request_key)` odczytuje `etag` i
  `last_modified`; żądanie wysyła `If-None-Match` i/lub `If-Modified-Since`.
- `record_success(pool, source_key, request_key, now, etag, last_modified,
  content_sha256)` zapisuje walidatory i hash po **przetworzeniu** odpowiedzi
  200, ustawia `status='OK'`, `next_allowed_at=NULL` i odświeża
  `source_freshness` (sukces/stale=false). `record_success` należy wywoływać
  dopiero po udanym parse/upsercie/archiwizacji (albo odroczyć zapis do
  commitu transakcji); błąd parsowania, body, S3 lub walidacji musi zakończyć
  się `record_error`/`record_request_error`, a nie fałszywym sukcesem.
- `record_not_modified(pool, source_key, request_key, now)` obsługuje 304:
  zachowuje poprzednie walidatory i hash, ustawia `status='NOT_MODIFIED'`,
  czyści `next_allowed_at` i odświeża freshness. 304 oznacza „bez zmian”:
  nie pobiera się ponownie snapshotu, nie nadpisuje danych i nie robi prune.
  Identyczny `content_sha256` przy odpowiedzi 200 jest traktowany jak brak
  zmian (skip parse/upsert/prune) i również kończy się
  `record_not_modified`/`NOT_MODIFIED`.
- `record_request_error(pool, source_key, request_key, now, status, message,
  next_allowed_at)` (nowy, transakcyjny API z T13/T14) zapisuje
  `ERROR`/`RATE_LIMITED` w `fetch_cache` oraz `source_freshness.last_attempt_at`/
  `last_error`; dla zwykłego `ErrorStatus::Error` **nie rusza**
  `fetch_budget.next_allowed_at` (bramka budżetu źródła zostaje nienaruszona,
  a backoff działa per żądanie przez `fetch_cache.next_allowed_at`); dla
  `ErrorStatus::RateLimited` aktualizuje `fetch_budget.next_allowed_at`
  transakcyjnie (`GREATEST(existing, next_allowed_at)`). `record_error` jest
  starszym API zgodności (używanym m.in. w `uke-ingestor`) i nadal może
  podnosić bramkę budżetu, gdy podano `next_allowed_at`. Komunikat błędu musi
  być zredagowany (bez URL, tokenu, query, body, presigned URL).
- `reserve_budget(pool, source_key, now)` rezerwuje jednostkę w oknie
  **rolling 24 h** (przesuwającym się od `window_started_at`).
  `reserve_daily_budget(pool, source_key, now)` rezerwuje jednostkę w dobie
  **UTC** (reset o północy UTC, np. limit dzienny OpenCelliD).
- `fetch_cache.next_allowed_at` jest sprawdzany przed wysłaniem żądania
  (`cache_backoff_active`), tak aby błąd jednego żądania nie blokował
  pozostałych żądań ani nie omijał backoffu. Retry/backoff dotyczy wyłącznie
  429, 5xx, błędów transportu/timeoutów i przerwanych body; 4xx inne niż 429
  nie są retry'owane. Dla 429/5xx opóźnienie retry to maksimum backoffu i
  `Retry-After`; jeśli `Retry-After` przekracza dopuszczalne opóźnienie w
  runie, żądanie kończy się `record_request_error` z bramką
  `next_allowed_at` bez natychmiastowego retry. Każdy błąd końcowy ma
  zarejestrowany błąd z `next_allowed_at` (dla 429 z `Retry-After`, gdy jest
  poprawny).

### Budżet: jedno `reserve_budget` na run + jawny limit `RequestCap`

Po korekcie T13/T14 (audyt 2026-12-18) **wielo-żądaniowe źródła
`worker-runtime` rezerwują budżet źródła raz na run** (`reserve_budget` /
`reserve_run_budget`), a nie przed każdym żądaniem. `source_catalog.daily_budget`
i `refresh_interval_secs` pozostają limitem/kadencją **runu** (bramka
`fetch_budget`). Wewnątrz runu liczbę żądań HTTP ogranicza jawny,
przetestowany stały limit per-run `http_cache::RequestCap` (+
`acquire_request_slot`):

| Moduł (`worker-runtime/src/sources/`) | `MAX_REQUESTS_PER_RUN` |
| --- | --- |
| `gios_air_quality.rs` | 400 |
| `sipam.rs` | 60 |
| `emodnet_bathymetry.rs`, `emodnet_habitats.rs` | 20 |
| `emodnet_ha.rs` | 40 |
| `atlas.rs` | 8 |
| `lorawan.rs` | 40 |
| `osm_overpass.rs` | 64 (16 zapytań × primary + 3 mirrory) |
| `celestrak.rs` | 4 |
| `satnogs.rs` | 2 |
| `noaa_swpc.rs` | 17 |
| `uke_numbering.rs` | 14 |
| `openaip.rs` | 3 |
| `ourairports.rs` | 4 |
| `uke_broadcast.rs` (DAB/DVB) | 2 (listing + ZIP) |
| `allstar.rs`, `pzk.rs`, `brandmeister_talkgroups.rs`, `m17.rs` | 1 |
| `geonames.rs` | 4 (1 próba + 3 retry) |
| `peeringdb.rs` | 27 (9 obiektów × 3 próby) |
| `osm_network_routes.rs` | 3 (jeden POST Overpass + retry; wyjątek bez nagłówków warunkowych) |
| `emodnet_cables.rs` | 360 (6 warstw × 20 stron × 3 próby) |
| `worldbank_bandwidth.rs` | 6 (2 wskaźniki × 3 próby) |
| `cloudflare_radar.rs` (root crate, re-export w `sources`) | 9 (3 endpointy × 3 próby) |

Pozostałe pojedynczo-żądaniowe źródła `worker-runtime` (`radioid`,
`uke_hotspots`, `uke_telecom_operators`, `uke_siib_broadband`,
`uke_unlicensed_equipment`, `opencellid`) rezerwują budżet raz na
wykonywane żądanie/run zgodnie z ich pojedynczym żądaniem; OpenCelliD używa
`reserve_daily_budget` (doba UTC, 2 pobrania/dzień). Wyczerpanie
`RequestCap` zapisuje `ERROR` na odmówionym kluczu żądania, zatrzymuje dalsze
HTTP i — dla źródeł buforujących przed zapisem — kończy się błędem przed
częściowymi zapisami. Wyczerpany budżet źródła oznacza zero żądań HTTP i zero
zapisów danych/soft-delete. Wyjątkiem jest `uke-ingestor`: rezerwuje jednostkę
**przed każdą próbą HTTP** (discovery, download, retry), a źródła z
`refresh_interval_secs IS NULL` inicjalizują per-request
`fetch_budget.min_interval_secs=0`, nadal honorując `next_allowed_at` z
błędów/`Retry-After`.

## Klucze per request i redakcja

Każde żądanie ma **własny stabilny, zredagowany `request_key`**. Zakazane są
surowe URL-e, query stringi, tokeny, klucze API, presigned URL-e, adresy e-mail
i wartości z `@`. Preferowane są stałe aliasy lub deterministyczne skróty
(np. 16 znaków hex SHA-256). Przykłady:

| Źródło / proces | `request_key` |
| --- | --- |
| dane.gov.pl (7 źródeł `uke-ingestor`: RRL, RADIOLINK, PWP, BROADCAST_RADIO, BROADCAST_TV, AMATEUR, GSM) | `dane:{dataset_id}:resources:page:{page}` np. `dane:1070:resources:page:1` |
| UKE BIP (wspólny cache Airport/Registry, `source_key='AIRPORT'`) | `bip:UKE_BIP:page:1` |
| PLK / PKP (osobno indeks i strona roczna) | `plk:index`, `plk:year:2026` (lub `plk:page:{hash}` gdy brak roku) |
| download snapshotu `uke-ingestor` | `uke:{source_type}:{dataset_id}:resource:{stable_short_hash}`, np. `uke:RRL:1070:resource:11a5dfd6bb7b9c17` |
| OpenCelliD (token-gated MCC 260) | `opencellid:mcc:260` |
| GeoNames (`geonames-cities-europe`) | `geonames:cities15000` |
| PeeringDB (`c13-peeringdb`) | `peeringdb:{object}:0` dla `fac`/`ix`/`org`/`net`/`carrier`/`netfac`/`netixlan`/`carrierfac`/`ixfac` |
| BrandMeister (`live-workers`) | `brandmeister:device:v2` |
| FM Poland (`live-workers`) | `fmpoland:api` |
| WebSDR (`live-workers`) | `websdr:{receiver_uuid}` (UUID z DB, nie URL) |
| Meshtastic / MeshCore (`live-workers`) | `meshtastic:nodes`, `meshcore:nodes` |
| GIOS (`worker-runtime`) | `gios:list:page:{page}`, `gios:index:{station_id}` |
| WFS / SIPAM / EMODnet | `{prefix}:{layer}:page:{start}` / `{prefix}:{layer}:pl:bbox:page:{start}`, np. `sipam:{layer}:4326:page:{start}`, `emodnet_ha:{layer}:pl:page:{start}`, `emodnet_bathy:wfs:contours:pl:bbox:page:{start}`, `emodnet_habitats:wfs:eusm2025_eunis2019_800:pl:bbox:page:{start}` |
| RIPE Atlas | `atlas:page:1`, `atlas:page:2` |
| OSM Overpass (POST) | `osm:overpass:{query_key}:{endpoint_alias}` (np. `osm:overpass:pl-dolnoslaskie:overpass-api-de`; bez surowych URL-i) |
| LoRaWAN | `lorawan:page:{offset}` |
| `noaa_swpc`, `uke_numbering`, `openaip`, `ourairports`, `celestrak` | `noaa_swpc:{name}`, `uke_numbering:{category}`, `openaip:{filename}`, `ourairports:{filename}`, `celestrak:{group}` |
| Snapshoty `allstar`, `pzk`, `brandmeister_talkgroups`, `m17` | `{source}:snapshot` (`allstar:snapshot`, `pzk:snapshot`, `brandmeister_talkgroups:snapshot`, `m17:snapshot`) |
| `satnogs` | `satnogs:satellites`, `satnogs:transmitters` |
| UKE broadcast (DAB/DVB) | `uke_broadcast:{SOURCE}:resources`, `uke_broadcast:{SOURCE}:resource:{resource.id}` |
| OSM network routes (`osm-network-routes`, POST) | `osm-network-routes:overpass:europe:{endpoint_alias}` (alias `overpass-api-de`, `dresel`, `vk-maps`, `private-coffee` lub `endpoint-<8hex>`; bez surowych URL-i) |
| EMODnet cables (`emodnet-ha-cables`) | `emodnet_ha_cables:{layer}:page:{start_index}` |
| World Bank/ITU (`worldbank-bandwidth`) | `worldbank:indicator:IT.NET.BNDW`, `worldbank:indicator:IT.NET.BNDW.PC` |
| Cloudflare Radar (`cloudflare-radar`) | `cloudflare_radar:outages`, `cloudflare_radar:quality_iqi`, `cloudflare_radar:http_timeseries` (token tylko w nagłówku `Authorization`, nigdy w kluczu/cache/logu) |
| pozostałe źródła `uke-ingestor`/`worker-runtime` | `radioid:user.csv`, `uke_hotspots:resource`, `uke_telecom_operators:resource`, `uke_siib_broadband:resource`, `uke_unlicensed_equipment:resource` — bez tokenów/query/URL-i |

Redakcja: `http_cache::redacted_key` i `without_url_message` usuwają URL-e,
query, userinfo i tokeny z kluczy oraz komunikatów błędów; błędy transportu
korzystają z `error.without_url()`/zredagowanego URL-a. Dotyczy to też
ćwiczeń testowych z tokenem w query (np. `?token=supersecret`).

**SondeHub (`live-workers`) jest jawnym wyjątkiem:** presigned GET na każdym
connect/reconnect nie jest cache'owany i nie może pojawić się w
`fetch_cache`, DB, logach ani błędach; token w query żyje tylko w runtime.
Presigned GET ma lokalny `PresignedLimiter` (minimalny odstęp, multiplikatywny
backoff, obsługa `Retry-After`, reset po sukcesie), a URL-e w logach/błędach są
redagowane. Strumień MQTT-over-WSS nie podlega cache HTTP. APRS to strumień
TCP poza cache HTTP.

## Pokrycie workerów i CLI

### `worker-runtime` — HTTP workers objęte cache/budżetem

| Moduły (`backend/crates/worker-runtime/src/sources/`) | Kontrakt |
| --- | --- |
| `allstar.rs`, `m17.rs`, `brandmeister_talkgroups.rs`, `radioid.rs`, `pzk.rs` | per-request klucze, conditional GET, jedno `reserve_budget`/run, `RequestCap` 1 dla snapshotów, `record_*`; odroczony sukces/304 do commitu; skip dup. `hash` |
| `celestrak.rs`, `satnogs.rs`, `noaa_swpc.rs` | per-request/cache budżet; `celestrak` RequestCap 4 (403 „not updated” to skip, 5xx backoff), `satnogs` 2 (304/hash skip), `noaa_swpc` 17 (izolacja produktów, restore freshness) |
| `openaip.rs`, `ourairports.rs`, `uke_numbering.rs` | per-request klucze (3/4/14), conditional GET/304, hash skip, odroczony sukces po imporcie, restore `last_success_at` przy błędzie |
| `wfs.rs` | współdzielony helper WFS (klucze per strona/layer, conditional GET, 304, deferred page writes); **nie ma własnego `RequestCap`** — limit przekazuje wywołujące źródło (`sipam` 60, `emodnet_bathymetry` 20, `emodnet_habitats` 20, `emodnet_ha` 40) |
| `sipam.rs`, `emodnet_bathymetry.rs`, `emodnet_habitats.rs`, `emodnet_ha.rs`, `gios_air_quality.rs` | klucze per strona/stacja/layer, `RequestCap` odpowiednio 60/20/20/40/400, deferred page writes, all-304 bez rewrite, częściowa awaria bez prune |
| `atlas.rs`, `osm_overpass.rs`, `lorawan.rs` | osobne klucze stron/query/offsetów; `atlas` cap 8, `lorawan` cap 40; **OSM Overpass POST** jawnie bez nagłówków warunkowych (wyjątek semantyczny POST), ale z hashem treści, kluczem per endpoint i budżetem/cap 64 |
| `uke_broadcast.rs` (DAB/DVB), `uke_hotspots.rs`, `uke_numbering.rs`, `uke_siib_broadband.rs`, `uke_telecom_operators.rs`, `uke_unlicensed_equipment.rs` | wspólny `http_cache.rs`, klucze per strona/kategoria/zasób, `record_*` na każdej ścieżce; `uke_broadcast` cap 2 na listing + ZIP |
| `geonames.rs` | worker `geonames-cities-europe`, klucz `geonames:cities15000`, `RequestCap` 4, 304/hash skip, soft-delete tylko GEONAMES |
| `peeringdb.rs` | 9 snapshotów `peeringdb:{object}:0`, `RequestCap` 27, jeden `reserve_budget`/run, transakcyjny commit/soft-delete tylko PEERINGDB, walidatory zapisywane po commicie; opcjonalny fallback offline `PEERINGDB_SNAPSHOT_DIR` (pliki `{object}-0.json` po `peeringdb-py`, bez automatycznego spadku na API) |
| `osm_network_routes.rs`, `emodnet_cables.rs` | Wave 7 workery tras: `osm-network-routes` (ODbL, jeden POST Overpass, wyjątek bez conditional headers, hash treści, klucz `osm-network-routes:overpass:europe:{endpoint_alias}`, `RequestCap` 3, `record_*` na każdej ścieżce, rollback bez prune) i `emodnet-ha-cables` (CC BY 4.0, WFS 6 warstw `count=100`/`startIndex`, klucze `emodnet_ha_cables:{layer}:page:{start_index}`, conditional GET/304, hash skip, `RequestCap` 360, wszystkie warstwy przed jednym commitem, częściowa awaria bez prune/audytu i z zachowaniem poprzednich walidatorów) |
| `worldbank_bandwidth.rs` | worker `worldbank-bandwidth`: 2 wskaźniki z kluczami `worldbank:indicator:IT.NET.BNDW`/`.PC`, `RequestCap` 6, jedno `reserve_budget`/run (seed `daily_budget=24`, refresh 3600 s), conditional GET/304/hash skip, mieszany 304/200 zachowuje niezmieniony wskaźnik, oba wskaźniki wymagane, atomowy rollback przy błędzie; fallback offline `network-bandwidth-import` |
| `cloudflare_radar.rs` (root crate, re-export `sources::cloudflare_radar`) | worker `cloudflare-radar`: 3 endpointy (outages 7d/limit 100, quality IQI 7d, HTTP timeseries 7d agg 1d), klucze `cloudflare_radar:{outages,quality_iqi,http_timeseries}`, `RequestCap` 9, jedno `reserve_budget`/run, bearer z env `CLOUDFLARE_RADAR_API_TOKEN` przekazywany shared helperem `http_cache::fetch_conditional_with_headers` (token nigdy w cache/logach/błędach), **brak/pusty token ⇒ zero HTTP**. `record_*` na każdej ścieżce, deferred cache writes, brak body/sekretów w `fetch_cache` |

Wspólny helper bramki źródeł `worker-runtime/src/network_sources.rs` jest
używany przez offline importy sieciowe (`network_refs`, `network_routes_import`,
`network_routing`, `network_perf`, `network_coverage`, `network_facility_context`)
oraz worker `cloudflare-radar`/`world_bank` (przez `source_gate_open`) i ma
stałą kolejność stanów: brak źródła → `Missing`; licencja `rejected`/
niezatwierdzona → `Pending`; wyłączone → `Disabled`; brak `consent_reference`/
`consent_date` przy `consent_required=true` → `Pending`; w przeciwnym razie
`Approved`. Wspólna allowlista 50 kodów kraju (`SUPPORTED_COUNTRY_CODES`)
zapobiega dryfowi między importerami; nie duplikuj tej logiki.

Wyjątki `worker-runtime` (allowlista skryptu): `bts_matcher.rs` (DB-only,
`fetch_mode='DATABASE'`, zero HTTP), `network_history.rs` (DB-only worker
`network-history-snapshot`; nie używa HTTP/cache/fetch-runtime), `repeaterbook.rs`
(manual blob-store, brak pobierania HTTP) oraz offline CLI `network-*` (w tym
`network-route-import`, `network-bandwidth-import`, `network-performance-import`,
`network-routing-import`, `network-ixp-traffic-import`, `network-ooni-import`,
`network-coverage-import`, `network-facility-context-import`,
`network-ref-import`). Nie wolno używać plików wyjątków jako wzorca dla nowego
workera HTTP.

### `live-workers`

| Moduły (`backend/crates/live-workers/src/sources/`) | Kontrakt |
| --- | --- |
| `brandmeister.rs`, `fm_poland.rs` (wspólny helper `sources/mod.rs::run_repeater_poll`) | `fetch_cache` + `fetch_runtime` raz na poll; klucze `brandmeister:device:v2`/`fmpoland:api`; conditional GET/304, `record_success`/`record_not_modified`/`record_error`, bez reconcile przy błędzie; budżet wyczerpany = zero HTTP/DB |
| `web_sdr.rs`, `db.rs` | per-receiver klucz `websdr:{receiver_uuid}`, conditional GET/304, **304 = ONLINE** (nie `OFFLINE`; zachowuje `users`, aktualizuje `last_checked`/`last_online` i zapisuje `NOT_MODIFIED`), błąd = `OFFLINE` + `ERROR` + per-receiver backoff; jedno źródłowe `reserve_budget` na run + per-receiver `fetch_cache.next_allowed_at`; błędy redagowane |
| `mesh.rs` | Meshtastic/MeshCore: `meshtastic:nodes`/`meshcore:nodes`, conditional GET, 304 jako `record_not_modified`, hash skip (`body_sha256`), jedno `reserve_budget` na poll; `mesh_source_state` nie wystarcza jako substytut `fetch_runtime`; źródła wyłączone odrzucają przed żądaniem/budżetem |
| `sondehub.rs` | **wyjątek:** MQTT/WSS stream + presigned GET bez cache; brak wiersza `fetch_cache`, redagowane URL/token w logach i błędach, lokalny `PresignedLimiter` |
| `aprs.rs` | **wyjątek:** strumień TCP poza cache HTTP |

Konfiguracja `live-workers`: FM Poland domyślnie używa HTTPS
(`https://reflector.fm-poland.pl/api/`); `http://` jest odrzucane (również
przy walidacji runtime i z komunikatem) chyba że jawnie ustawiono
`FM_POLAND_ALLOW_INSECURE_HTTP=true` (z ostrzeżeniem w logu). Opcjonalne
nadpisania endpointów: `LIVE_FM_POLAND_URL`, `LIVE_BRANDMEISTER_URL`,
`SONDEHUB_PRESIGNED_URL`; `Debug` konfiguracji redaguje URL-e i tokeny.
Klucze cache: `BRANDMEISTER`/`brandmeister:device:v2`,
`FM_POLAND`/`fmpoland:api`, `WEBSDR`/`websdr:{receiver_uuid}`,
`MESHTASTIC`/`meshtastic:nodes`, `MESHCORE`/`meshcore:nodes`.

### `uke-ingestor` (10 źródeł)

`backend/crates/uke-ingestor/src/http.rs` jest centralnym `HttpClient`:
conditional GET z `fetch_cache`, `reserve_budget` przed discovery, downloadem
i każdą próbą retry, retry/backoff 429/5xx/transport/timeout, `record_*`
na każdej ścieżce (discovery, download, parse/body, timeout, 4xx, S3/parse).
Brak body i sekretów w `fetch_cache`. Źródła z `refresh_interval_secs IS NULL`
inicjalizują `fetch_budget.min_interval_secs=0`, aby discovery + download w
jednym runie nie spały 60 s; dotyczy to wyłącznie braku istniejącego wiersza
`fetch_budget` (`ON CONFLICT DO NOTHING` — istniejące wiersze, w tym z
nie-NULL interwałem katalogowym, nie są modyfikowane), a `next_allowed_at` z
błędów nadal obowiązuje.

- Discovery dane.gov.pl (7 źródeł) → `dane:{dataset_id}:resources:page:{page}`.
- UKE BIP → `bip:UKE_BIP:page:1`, współdzielony przez Airport i Registry
  (`source_key='AIRPORT'`): drugi source dostaje 304 lub ciało z pamięci
  procesu zamiast ponownego pobrania listy. 304 discovery jest mapowane na
  ostatnie snapshoty z `ingest_runs` (w tym nieudane/oczekujące), więc
  `find_successful_run` pomija download snapshotu; przy braku rekonstrukcji
  wykonywany jest jednorazowy fallback bez nagłówków warunkowych.
- PLK → `plk:index` oraz `plk:year:{rok}` (osobne wpisy dla indeksu i strony
  rocznej).
- Download snapshotu → `uke:{source_type}:{dataset_id}:resource:{stable_short_hash}`.
  - `304` na downloadzie (bez `--force`) pomija PUT i nie tworzy nowego
    `ingest_runs`; zmiana treści pobiera i zapisuje nowy content-addressed
    obiekt. `--force` jawnie omija dedup `find_successful_run`/S3 i nadal
    wysyła najpierw żądanie warunkowe (przy 304 ponawia bez warunków po ciało),
    a następnie wykonuje PUT i nowy `ingest_runs`.
  - S3 (`src/s3.rs`) pozostaje jedynym magazynem surowych bajtów. Pipeline
    sprawdza `HEAD`/istnienie obiektu i content-addressed klucz
    `uke/{source}/{dataset_id}/{snapshot_date}/{sha256}-{filename}` (+
    `.manifest.json`); istniejący obiekt i manifest nie są ponownie PUT-owane
    poza `--force`. Błąd S3/parse walidacji → `record_error` + `FAILED`
    `ingest_runs`, bez fałszywego sukcesu. Harmonogram `rf-ingest-monthly`
    pozostaje bez zmian. Opcjonalne testowe/proxy nadpisania:
    `INGEST_DANE_API_BASE`, `INGEST_UKE_BIP_PAGE_URL`, `INGEST_PLK_PAGE_URL`.

### `watchdog-bot` i wyjątki allowlisty

- `watchdog-bot` jest jawnym wyjątkiem: powiadomienia POST (Discord,
  Telegram, WebPush), health-checki GET i dead-man switch nie są cache'em
  danych źródeł. Nie wolno zapisywać ich URL-i/tokenów w `fetch_cache`.
- Offline CLI (allowlista): `network-history-snapshot` (DB-only),
  `network-ref-import`, `network-route-import`, `network-performance-import`,
  `network-bandwidth-import`, `network-routing-import`,
  `network-ixp-traffic-import`, `network-ooni-import`,
  `network-coverage-import`, `network-facility-context-import` oraz rodzina
  `network-*_import`/`network-*-import`. CLI importujące pliki lokalne nie
  są workerami HTTP; jeśli przyszły CLI wykonuje HTTP po dane, musi przejść
  przez `fetch-runtime` albo zostać jawnie dodany do allowlisty z
  uzasadnieniem.
- Jawna allowlista skryptu polityki: `repeaterbook.rs`, `bts_matcher.rs`,
  `aprs.rs`, `sondehub.rs`, `network-history-snapshot`, offline CLI
  `network-*-import`/`network-*_import`, cały crate `watchdog-bot`.
- Wyjątek semantyczny (nie allowlista): OSM Overpass POST bez nagłówków
  warunkowych, ale z kluczami/hashem/budżetem/capem; UKE broadcast z
  jawnym per-run capem 2 (listing + ZIP).

## Testy i checklista PR

Uruchom przed commitem:

- `(cd backend && cargo test -p <crate>)` oraz testy ignored z lokalną bazą
  (`(cd backend && cargo test -p <crate> -- --ignored)` z `DATABASE_URL`); testy mock HTTP/S3
  powinny sprawdzać: 200→304 i zapis ETag/Last-Modified, 304 bez ponownego
  downloadu/PUT/ingest_runs oraz bez prune, zmianę treści → download+PUT,
  transport/500/429/timeout → `record_request_error`/`record_error` +
  `next_allowed_at` + brak fałszywych zapisów i soft-delete, wyczerpany
  budżet/cap → zero dalszych żądań/zapisów, brak body/sekrętów w
  `fetch_cache`, stabilne zredagowane klucze per request, współdzielenie
  cache BIP, `--force`/`--snapshot`/`--dry-run` bez regresji oraz dedup S3.
- `./scripts/tests/check-worker-cache-policy.sh --self-test` oraz
  `./scripts/tests/check-worker-cache-policy.sh` (musi być zielony; nowy plik
  HTTP bez `fetch_runtime`/`fetch_cache` albo wspólnego helpera `http_cache`
  używającego `fetch_runtime`, i bez allowlisty, failuje). Skrypt rozpoznaje
  wspólny helper `worker-runtime/src/sources/http_cache.rs` tylko wtedy, gdy
  sam używa kontraktu `fetch_runtime`/`fetch_cache`. `--self-test` obejmuje
  m.in. obejścia przez aliasowane importy (`use ... as ...`), `extern crate
  fetch_cache`/`fetch_runtime`, komentarze/stringi oraz niepełne helpery.
  Pełny skan Wave 7 raportuje `worker cache policy ok: 95 scanned, 27 allowlisted` (workery
  HTTP Wave 7 są skanowane; offline CLI i DB-only `network-history-snapshot`
  są w allowliście jako `network-*-import`/`network-history-snapshot`).
- `./scripts/check-docs.sh` (jeśli zmieniono dokumentację) i
  `(cd backend && cargo fmt)`/`(cd backend && cargo clippy --workspace --all-targets -- -D warnings)` dla zmienionego crate'a.
- Testy źródła: bramka `scripts/check-source-catalog.sh`,
  `scripts/tests/test-source-catalog-gate.sh`, a dla nowego źródła HTTP
  również opis w [`network-data.md`](network-data.md)/
  [`source-onboarding.md`](source-onboarding.md).

Checklista PR:

- [ ] Każde żądanie HTTP ma stabilny, zredagowany `request_key` i osobny wpis
      `fetch_cache` (brak surowych URL-i/query/tokenów/presigned/body).
- [ ] `conditional_headers` → `If-None-Match`/`If-Modified-Since`; 304 →
      `record_not_modified` i brak zbędnego parse/upsert/prune/downloadu
      (wyjątkiem tylko POST OSM Overpass: hash/klucz per endpoint/budżet).
- [ ] Budżet: jedno `reserve_budget` na run + udokumentowany, przetestowany
      `RequestCap` per-run dla źródeł wielo-żądaniowych, albo jawnie
      udokumentowany budżet per request (`uke-ingestor`); wyczerpanie budżetu
      = zero żądań i zapisów.
- [ ] Retry/backoff tylko dla 429/5xx/transport/timeout; `Retry-After`,
      per-request `fetch_cache.next_allowed_at` i bramka budżetu respektowane;
      zwykły `Error` nie przesuwa `fetch_budget.next_allowed_at`, a
      `RateLimited` robi to transakcyjnie.
- [ ] `record_success` po udanym przetworzeniu/commicie (lub odroczone),
      `record_request_error`/`record_error` na każdej ścieżce błędu
      (transport/HTTP/parse/body/S3/walidacja), bez fałszywego sukcesu ani
      fałszywego soft-delete.
- [ ] Brak sekretów i body w `fetch_cache`, logach, błędach i `raw`; RODO
      minimalizacja bez zmian.
- [ ] Testy mock HTTP/ignored DB/S3 i zielony
      `check-worker-cache-policy.sh`; brak nowej migracji (reuse 0021).
- [ ] Nowy wyjątek tylko przez jawny wpis w allowliście skryptu i tabeli w
      tym runbooku, z uzasadnieniem w PR (np. offline CLI, DB-only
      `bts-matcher`/`network-history-snapshot`, blob manual, TCP, presigned
      no-cache, watchdog-bot).
- [ ] Worker/CLI sieciowy używa wspólnego gate'u źródeł (`enabled AND
      license_status='approved'` + `consent_reference`/`consent_date` dla
      `consent_required=true`) i nie omija go w kodzie; tokeny (np.
      `CLOUDFLARE_RADAR_API_TOKEN`) tylko env/Coolify.
- [ ] Dla nowego źródła HTTP: pełny wpis w `source-onboarding.md` i
      `network-data.md` (jeśli sieciowe) + atrybucja/RODO + budżet w
      `source_catalog` zgodny z limitami źródła.

## Zasada dla nowego workera HTTP

**Nowy HTTP worker/CLI = klucze per request + conditional GET/hash + budżet
(jedno `reserve_budget`/run + jawny `RequestCap` dla wielu żądań albo
udokumentowany budżet per request) + `record_*` na każdej ścieżce + brak
body/sekrętów w `fetch_cache`.** Nowy moduł HTTP bez `fetch_runtime`/
`fetch_cache` (lub zatwierdzonego wspólnego helpera `http_cache`) i bez wpisu
allowlisty jest błędem CI (skrypt polityki). Wyjątki (offline CLI, DB-only
matcher/network-history-snapshot, repeaterbook manual blob, APRS TCP,
SondeHub MQTT/WSS + presigned no-cache, watchdog-bot) są wyłącznie
wymienione w allowliście i uzasadnione w PR. Źródła onboardsuj zgodnie z
[`source-onboarding.md`](source-onboarding.md); współdzielony schemat i
granty weryfikuje [`scripts/check-schema.sql`](../../scripts/check-schema.sql).
