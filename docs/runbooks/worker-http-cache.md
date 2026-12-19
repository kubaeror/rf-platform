# Polityka cache HTTP, budżetów i redakcji workerów

Ten runbook jest międzyprojektową checklistą dla każdego procesu, workera,
CLI lub ingestora, który wykonuje żądania HTTP po dane. Wspólny kontrakt
obejmuje `worker-runtime`, `live-workers`, `uke-ingestor` (10 źródeł),
`watchdog-bot` (jawny wyjątek) oraz offline CLI. Egzekwuje go statyczny skrypt
[`scripts/tests/check-worker-cache-policy.sh`](../../scripts/tests/check-worker-cache-policy.sh)
razem z allowlistą wyjątków opisaną niżej.

## Schemat `fetch_cache` (migracja 0021)

Migracja [`0021_fetch_runtime.sql`](../../backend/migrations/0021_fetch_runtime.sql)
tworzy trzy tabele runtime: `fetch_cache`, `fetch_budget` i
`source_freshness`. `fetch_cache` jest wyłącznie cache'em **metadanych**:

| Kolumna | Znaczenie |
| --- | --- |
| `source_key` | Klucz z `source_catalog(key)` (FK, `ON DELETE CASCADE`); właściciel źródła. |
| `request_key` | Stabilny, zredagowany klucz pojedynczego żądania (PK razem z `source_key`). |
| `etag` | Walidator `ETag` z ostatniej odpowiedzi 200 (wysyłany jako `If-None-Match`). |
| `last_modified` | Walidator `Last-Modified` z ostatniej odpowiedzi 200 (wysyłany jako `If-Modified-Since`). |
| `content_sha256` | SHA-256 ciała odpowiedzi 200 (64 znaki hex); nigdy samo ciało. |
| `fetched_at` | Czas ostatniej próby/zapisu wiersza. |
| `expires_at` | Kolumna zarezerwowana; **nieużywana**, brak TTL i automatycznego wygasania. |
| `next_allowed_at` | Opcjonalna bramka ponownej próby po błędzie/rate-limicie. |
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
  dopiero po udanym parse/upsercie/archiwizacji; błąd parsowania, body, S3 lub
  walidacji musi zakończyć się `record_error`, a nie fałszywym sukcesem.
- `record_not_modified(pool, source_key, request_key, now)` obsługuje 304:
  zachowuje poprzednie walidatory i hash, ustawia `status='NOT_MODIFIED'`,
  czyści `next_allowed_at` i odświeża freshness. 304 oznacza „bez zmian”:
  nie pobiera się ponownie snapshotu, nie nadpisuje danych i nie robi prune.
- `record_error(pool, source_key, request_key, now, status, message,
  next_allowed_at)` zapisuje `ERROR` (`ErrorStatus::Error`) albo
  `RATE_LIMITED` (`ErrorStatus::RateLimited`), aktualizuje
  `source_freshness.last_attempt_at/last_error` oraz — gdy podano
  `next_allowed_at` — podnosi bramkę `fetch_budget.next_allowed_at`. Komunikat
  błędu musi być zredagowany (bez URL, tokenu, query, body, presigned URL).
- `reserve_budget(pool, source_key, now)` rezerwuje jednostkę w oknie
  **rolling 24 h** (przesuwającym się od `window_started_at`). Jest to
  domyślny budżet większości źródeł i `uke-ingestor`.
- `reserve_daily_budget(pool, source_key, now)` rezerwuje jednostkę w dobie
  **UTC** (reset o północy UTC, np. limit dzienny OpenCelliD).
- Oba budżety respektują `daily_limit` oraz `min_interval_secs` z
  `fetch_budget`/`source_catalog`; `next_allowed_at` może też pochodzić z
  `record_error` (`Retry-After`). Rezerwacja musi nastąpić **przed każdym
  żądaniem HTTP** (w tym discovery, downloadem, stroną paginacji, każdą
  próbą retry). Wyczerpany budżet oznacza zero dalszych żądań HTTP i zero
  zapisów danych/soft-delete; źródła bez jawnego `refresh_interval_secs`
  (np. per-request źródła `uke-ingestor`) inicjalizują minimalny interwał
  per-request jako 0, ale nadal honorują bramkę `next_allowed_at` po błędzie.
- Retry/backoff dotyczy wyłącznie 429, 5xx, błędów transportu/timeoutów i
  przerwanych body; 4xx inne niż 429 nie są retry'owane. Dla 429/5xx
  opóźnienie retry to maksimum backoffu i `Retry-After`; jeśli `Retry-After`
  przekracza dopuszczalne opóźnienie w runie, żądanie kończy się
  `record_error` z bramką `next_allowed_at` bez natychmiastowego retry. Każdy
  błąd końcowy ma `record_error` z `next_allowed_at` (dla 429 z `Retry-After`,
  gdy jest poprawny).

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
| BrandMeister (`live-workers`) | `brandmeister:device:v2` |
| FM Poland (`live-workers`) | `fmpoland:api` |
| WebSDR (`live-workers`) | `websdr:{receiver_id}` (UUID z DB, nie URL) |
| Meshtastic / MeshCore (`live-workers`) | `meshtastic:nodes`, `meshcore:nodes` |
| GIOS (`worker-runtime`) | `gios:list:page:{page}`, `gios:index:{station_id}` |
| WFS / SIPAM / EMODnet | `{prefix}:{layer}:page:{start}`, np. `sipam:{layer}:4326:page:{start}`, `emodnet_ha:{layer}:pl:page:{start}` |
| RIPE Atlas | `atlas:page:1`, `atlas:page:2` |
| OSM Overpass (POST) | `osm:overpass:{query_key}:{endpoint_alias}` (bez surowych URL-i) |
| LoRaWAN | `lorawan:page:{offset}` |
| pozostałe workery `worker-runtime` | stabilny alias per żądanie, np. `repeaterbook` wyjątek, `radioid:...`, `pzk:...`, `uke:...` — bez tokenów i query |

**SondeHub (`live-workers`) jest jawnym wyjątkiem:** presigned GET na każdym
connect/reconnect nie jest cache'owany i nie może pojawić się w
`fetch_cache`, DB, logach ani błędach; token w query żyje tylko w runtime.
Strumień MQTT-over-WSS nie podlega cache HTTP. APRS to strumień TCP poza cache
HTTP.

## Pokrycie workerów i CLI

### `worker-runtime` — 28 workerów HTTP objętych cache/budżetem

| Moduły (`backend/crates/worker-runtime/src/sources/`) | Kontrakt |
| --- | --- |
| `allstar.rs`, `m17.rs`, `brandmeister_talkgroups.rs`, `radioid.rs`, `pzk.rs` | per-request klucze, conditional GET, `reserve_budget`, `record_*` |
| `celestrak.rs`, `satnogs.rs`, `noaa_swpc.rs` | per-request/cache budżet i błędy; 403 „not updated” to skip, 5xx z backoffem |
| `openaip.rs`, `ourairports.rs`, `wfs.rs`, `opencellid.rs` | per-request klucze (OpenCelliD `opencellid:mcc:260`, `reserve_daily_budget` w dobie UTC) |
| `gios_air_quality.rs`, `sipam.rs`, `emodnet_bathymetry.rs`, `emodnet_habitats.rs`, `emodnet_ha.rs` | klucze per strona/stacja/layer, `reserve_budget` przed każdym żądaniem, częściowa awaria bez prune |
| `atlas.rs`, `osm_overpass.rs`, `lorawan.rs` | osobne klucze stron/query/offsetów; OSM POST jawnie bez nagłówków warunkowych, ale z hashem i budżetem |
| `uke_broadcast.rs`, `uke_dab.rs`, `uke_dvb.rs`, `uke_hotspots.rs`, `uke_numbering.rs`, `uke_siib_broadband.rs`, `uke_telecom_operators.rs`, `uke_unlicensed_equipment.rs` | wspólny `http_cache.rs`, klucze per strona/kategoria, `record_*` na każdej ścieżce |

Wyjątki `worker-runtime` (allowlista skryptu): `bts_matcher.rs` (DB-only,
`fetch_mode='DATABASE'`, zero HTTP) i `repeaterbook.rs` (manual blob-store,
brak pobierania HTTP). Nie wolno używać tych plików jako wzorca dla nowego
workera HTTP.

### `live-workers`

| Moduły (`backend/crates/live-workers/src/sources/`) | Kontrakt |
| --- | --- |
| `brandmeister.rs`, `fm_poland.rs`, `web_sdr.rs`, `mesh.rs` | `fetch_cache` + `fetch_runtime` per poll/odbiornik; 304 = bez zmian (WebSDR 304 nie oznacza `OFFLINE`); Meshtastic/MeshCore używają też `fetch_runtime` (samo `mesh_source_state` nie wystarcza dla HTTP) |
| `sondehub.rs` | **wyjątek:** MQTT/WSS stream + presigned GET bez cache; redagowany URL/token w logach i błędach, limit/backoff presigned GET |
| `aprs.rs` | **wyjątek:** strumień TCP poza cache HTTP |

### `uke-ingestor` (10 źródeł)

`backend/crates/uke-ingestor/src/http.rs` jest centralnym `HttpClient`:
conditional GET z `fetch_cache`, `reserve_budget` przed discovery i
downloadem (także retry), retry/backoff 429/5xx/transport/timeout, `record_*`
na każdej ścieżce (discovery, download, parse/body, timeout, 4xx, S3/parse).
Brak body i sekretów w `fetch_cache`.

- Discovery dane.gov.pl (7 źródeł) → `dane:{dataset_id}:resources:page:{page}`.
- UKE BIP → `bip:UKE_BIP:page:1`, współdzielony przez Airport i Registry
  (`source_key='AIRPORT'`): drugi source dostaje 304 lub ciało z pamięci
  procesu zamiast ponownego pobrania listy. 304 discovery jest mapowane na
  ostatnie udane snapshoty z `ingest_runs`, więc `find_successful_run` pomija
  download snapshotu; gdy nie ma czego zmapować, wykonywany jest jednorazowy
  fallback bez nagłówków warunkowych.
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
  pozostaje bez zmian.

### `watchdog-bot` i offline CLI (wyjątki)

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
  przez `fetch-runtime` albo zostać jawnie dodany do allowlisty z uzasadnieniem.

## Testy i checklista PR

Uruchom przed commitem:

- `cargo test -p <crate>` oraz testy ignored z lokalną bazą
  (`cargo test -p <crate> -- --ignored` z `DATABASE_URL`); testy mock HTTP/S3
  powinny sprawdzać: 200→304 i zapis ETag/Last-Modified, 304 bez ponownego
  downloadu/PUT/ingest_runs, zmianę treści → download+PUT, transport/500/429/
  timeout → `record_error` + `next_allowed_at` + brak fałszywych zapisów i
  soft-delete, wyczerpany budżet → zero żądań/zapisów, brak body/sekrętów w
  `fetch_cache`, stabilne zredagowane klucze per request, współdzielenie
  cache BIP, `--force`/`--snapshot`/`--dry-run` bez regresji oraz dedup S3.
- `./scripts/tests/check-worker-cache-policy.sh --self-test` oraz
  `./scripts/tests/check-worker-cache-policy.sh` (musi być zielony; nowy plik
  HTTP bez `fetch_runtime`/`fetch_cache` i bez allowlisty failuje).
- `./scripts/check-docs.sh` (jeśli zmieniono dokumentację) i
  `cargo fmt`/`cargo clippy` dla zmienionego crate'a.

Checklista PR:

- [ ] Każde żądanie HTTP ma stabilny, zredagowany `request_key` i osobny wpis
      `fetch_cache` (brak surowych URL-i/query/tokenów/presigned/body).
- [ ] `conditional_headers` → `If-None-Match`/`If-Modified-Since`; 304 →
      `record_not_modified` i brak zbędnego parse/upsert/prune/downloadu.
- [ ] `reserve_budget` albo `reserve_daily_budget` **przed każdym** żądaniem
      (w tym retry/paginacja) lub udokumentowany, przetestowany limit per-run;
      wyczerpanie budżetu = zero żądań i zapisów.
- [ ] Retry/backoff tylko dla 429/5xx/transport/timeout; `Retry-After` i
      `next_allowed_at` respektowane.
- [ ] `record_success` po udanym przetworzeniu, `record_error` na każdej
      ścieżce błędu (transport/HTTP/parse/body/S3/walidacja), bez fałszywego
      sukcesu ani fałszywego soft-delete.
- [ ] Brak sekretów i body w `fetch_cache`, logach, błędach i `raw`; RODO
      minimalizacja bez zmian.
- [ ] Testy mock HTTP/ignored DB/S3 i zielony
      `check-worker-cache-policy.sh`; brak nowej migracji (reuse 0021).
- [ ] Nowy wyjątek tylko przez jawny wpis w allowliście skryptu i tabeli w
      tym runbooku, z uzasadnieniem w PR.

## Zasada dla nowego workera HTTP

**Nowy HTTP worker/CLI = klucze per request + conditional GET/hash + budżet
per request + `record_*` na każdej ścieżce + brak body/sekrętów w
`fetch_cache`.** Nowy moduł HTTP bez `fetch_runtime`/`fetch_cache` i bez wpisu
allowlisty jest błędem CI (skrypt polityki). Źródła onboardsuj zgodnie z
[`source-onboarding.md`](source-onboarding.md); współdzielony schemat i
granty weryfikuje [`scripts/check-schema.sql`](../../scripts/check-schema.sql).
