# Warstwa sieciowa Europy — dane, import, bramki i RODO

Ten runbook operacyjny opisuje warstwę sieciową Europy (Wave 6): źródła,
bramki licencyjne, migracje, workery i offline CLI, deklarowaną pojemność
portów IXP, procedurę `--dry-run`, soft-delete, RODO oraz rozwiązywanie
problemów. Polityka HTTP/cache/budżetów dla workerów i CLI znajduje się w
[`worker-http-cache.md`](worker-http-cache.md), a ogólna lista kontrolna
nowych źródeł w [`source-onboarding.md`](source-onboarding.md).

## Zakres i granice

- Wave 6 obejmuje 17 zadań, migracje `0060_network_source_gate.sql`,
  `0061_network_cities.sql` i `0062_network_facilities.sql` oraz schemat 62
  (`EXPECTED_SCHEMA_VERSION = 62`). Wave 7 dodaje jedną skonsolidowaną
  migrację `0063_network_backbone.sql` (schemat 63) opisaną w sekcji Wave 7
  poniżej. Żadna fala nie dodaje nowej migracji cache HTTP: polityka
  cache/budżetów korzysta z `0021_fetch_runtime.sql` i istniejących tabel
  `fetch_cache`/`fetch_budget`/`source_freshness`.
- Zakres jest **niekomercyjny/badawczy**. Nie scrapujemy portali, nie
  zapisujemy w repozytorium, testach, logach ani bazie rzeczywistych danych
  źródłowych, snapshotów, surowych payloadów (`raw`), kontaktów, adresów
  e-mail/telefonów, osób kontaktowych (POC), adresów ani adresów IP.
- Warstwa sieciowa nie modyfikuje tabel `network_sites`, `stations`,
  `external_sites`, `broadcast_*`, `amateur_*`, `external_*` ani
  `infra_atlas_probe`. Wiersze zapisuje wyłącznie do tabel `network_*`.
- Dane miast, granic, obiektów, IXP i operatorów są bieżące (current-only).
  Endpointy API i MVT odrzucają `as_of` kodem `400`; nie istnieje historia
  `as_of` dla warstwy sieciowej.

## Migracje i role

```bash
cd backend
sqlx migrate run                    # 0060–0062, schemat 62
cd ..
./scripts/bootstrap-db-roles.sh     # granty ról po migracjach
./scripts/check-db-roles.sh
./scripts/check-source-catalog.sh
```

- `0060_network_source_gate.sql` dodaje do `source_catalog` kolumny
  `consent_required boolean NOT NULL DEFAULT false`, `consent_reference text`
  i `consent_date date`, kategorię `NETWORK_INFRA`, kategorie danych workera
  `NETWORK_CITIES`/`NETWORK_FACILITIES`/`NETWORK_ROUTES`/`SUBMARINE_CABLES`
  oraz seed `PEERINGDB` jako `approved`/`enabled` z `consent_required=false`.
- `0061_network_cities.sql` tworzy `geo_countries` (50 krajów),
  `network_cities`, `network_city_external_refs` i
  `network_city_boundaries`.
- `0062_network_facilities.sql` tworzy `network_operators`,
  `network_facilities`, `network_ixps`, `network_facility_operators`,
  `network_ixp_members`, `network_ixp_facilities` i
  `network_import_runs`, a także seedy `GEONAMES`, `GHSL_UCDB`,
  `EUROSTAT_GISCO`, `WIKIDATA` oraz workera `geonames-cities-europe`.
- Tabele `network_*` i `geo_countries` są zapisywane przez dedykowaną rolę
  `rf_network_worker` (workery sieciowe) lub ownera (offline CLI/importy).
  `rf_api` i `rf_backup` mają wyłącznie `SELECT`; `rf_worker`,
  `rf_ingestor`, `rf_live`, `rf_watchdog`, `rf_maint`, `rf_bts_matcher` i
  `PUBLIC` nie mają uprawnień. Szczegóły grantów:
  [`deploy/db/README.md`](../../deploy/db/README.md).

## Źródła, bramki i podstawy licencyjne

Bramka źródła wymaga `enabled = true AND license_status = 'approved'`
oraz — dla `NETWORK_INFRA` — niepustych `license`, `attribution`,
`terms_url` i `privacy_review`. `consent_required` jest opcjonalną bramką
przyszłych źródeł wymagających pisemnej zgody: źródło `consent_required =
true` i `approved` musi mieć wewnętrzne `consent_reference` (1–500 znaków)
i `consent_date`. Pola te nigdy nie trafiają do API, MVT, UI ani eksportów;
publicznie może być zwracane wyłącznie addytywne `consent_required`.

| Źródło | Status | Licencja / atrybucja | Zakres i nośnik |
| --- | --- | --- | --- |
| `GEONAMES` | approved + enabled, `consent_required=false` | **CC BY 4.0** — `© GeoNames (https://www.geonames.org/)` | Worker `geonames-cities-europe` pobiera oficjalny dump `cities15000.zip`, filtruje do `geo_countries.in_scope`, zapisuje allowlistowane pola miast (nazwa, współrzędne, populacja, strefa czasowa, kraj, ID) i ref `PRIMARY`/`HIGH`. |
| `GHSL_UCDB` | approved + enabled, `consent_required=false` | **CC BY 4.0** — `© European Union, Joint Research Centre — GHSL Urban Centre Database R2024A (CC BY 4.0)` | Offline CLI `network-ref-import` z lokalnego GeoJSON GHSL UCDB (np. `--kind boundaries --source GHSL_UCDB --format geojson`). |
| `OSM` | approved + enabled (istniejący, ODbL) | **ODbL 1.0** — `© OpenStreetMap contributors (https://www.openstreetmap.org/copyright)` | Offline CLI `network-ref-import` z lokalnego GeoJSON dla granic oraz obiektów z tagami `building=data_center` / `building=data_centre`; nie scraping. |
| `EUROSTAT_GISCO` | approved + enabled, `consent_required=false` | **Eurostat/GISCO non-commercial use** — widoczna atrybucja `© EuroGeographics for the administrative boundaries; Eurostat/GISCO` | Warunki niekomercyjne zaakceptowane 2026-12-18. Offline CLI `--source EUROSTAT_GISCO --format geojson` dla granic administracyjnych; użycie komercyjne wykluczone. |
| `PEERINGDB` | approved + enabled, `consent_required=false` | **PeeringDB AUP** — badania/analiza Internetu, użycie niekomercyjne; atrybucja `PeeringDB`; **brak bulk pass-on** | Worker `c13-peeringdb` pobiera wyłącznie oficjalne dzienne snapshoty `https://public.peeringdb.com/{fac,ix,org,net,carrier,netfac,netixlan,carrierfac,ixfac}-0.json`. Brak wymogu klucza API. Offline fallback: `PEERINGDB_SNAPSHOT_DIR` z lokalnymi plikami po `peeringdb-py`. |
| `WIKIDATA` | approved + enabled, `consent_required=false` | **CC0 1.0** — `Wikidata (https://www.wikidata.org/)` | Opcjonalne metadane miast; offline CLI `--kind cities --source WIKIDATA --format csv` (allowlista pól; bez osób fizycznych, kontaktów i notatek), nie źródło geometrii tras. |
| `OPENCELLID` | approved + enabled (istniejący, `0039`) | **CC BY-SA 4.0** — istniejąca atrybucja OpenCelliD | Opcjonalny kontekst komórkowy z notą jakościową/share-alike; nie mieszać z UKE ani pokryciem; poza warstwą sieciową. |

Uwaga o `WIKIDATA.privacy_review`: tekst pochodzi z wdrożonej migracji `0062`
(`CC0; import wyłącznie allowlistowanych pól o obiektach/operatorach/kablach
(bez osób fizycznych, kontaktów i notatek); opcjonalne wzbogacenie metadanych,
nie źródło geometrii tras.`) i różni się od późniejszej roboczej redakcji T1.
Migracja `0063` świadomie go nie przepisuje (wdrożone migracje są objęte sumą
kontrolną sqlx), a `scripts/check-schema.sql` przypina pełną wartość znak po
znaku; zmiana treści wymaga nowej migracji.

**Źródła przywrócone (badawcze) są poza Wave 6.** Pełna macierz dostępu i
outreachu jest w [`network-source-outreach.md`](network-source-outreach.md)
(migracja `0063` Wave 7, schema 63). Seedy tych źródeł (m.in.
TeleGeography/Infrapedia/Data Center Map/Submarine Networks/ITU BBMaps/IX-F/
IXPDB, CAIDA, RIPE RIS/RIPEstat/RPKI, bgp.tools, ENTSO-E, EU EED, IODA, ISOC
Pulse, IXP traffic, cloud/CDN PoP, CEF/TEN-T, ITU SNS, OSPAR/ICES/UNEP-MAP,
GEM, benchmarki PUE/WUE, FCC FSS/submarine landing licenses, IT AGCOM,
OpenCelliD/BeaconDB, OpenInfraMap/OpenGridWorks, portale krajowe) należą do
migracji `0063` Wave 7: 12 `approved+disabled` i 27 `pending+disabled`
(zgodnie z macierzą §2.6), wszystkie `enabled=false`, bez danych, workerów
ani importów. Nie dodawaj ich w Wave 6 i nie przełączaj automatycznie
licencji/ToS (`consent_reference`/`consent_date` dla `consent_required=true`).
`OPENCELLID` pozostaje istniejącym `approved+enabled` (0039) opcjonalnym
kontekstem komórkowym CC BY-SA 4.0 (crowdsourced/estymowane, nie
regulator/5G, share-alike; nie mieszać z UKE/pokryciem).

### Źródła pending/disabled i zgoda

- Nowe źródło startuje `enabled=false` i `license_status='pending'`.
  Źródło pending/disabled nigdy nie zwraca danych w API, MVT ani UI; UI
  pokazuje „Oczekuje na zgodę” i „Brak danych”.
- Dla źródła wymagającego pisemnej zgody ustaw `consent_required=true`;
  dopiero po uzyskaniu zgody zapisz w tickecie/PR dowód i wykonaj:

  ```sql
  UPDATE source_catalog
     SET license_status = 'approved',
         consent_reference = '<dokument lub link do zgody>',
         consent_date = 'YYYY-MM-DD',
         enabled = true
   WHERE key = '<SOURCE>';
  ```

  `consent_reference`/`consent_date` są dowodem wewnętrznym i nigdy nie są
  zwracane przez API/UI.
- Dla źródła `consent_required=false` (np. `OPEN_FIBRE_DATA` planowane w
  Wave 7) wystarczy weryfikacja licencji zbioru w PR (bez pól zgody);
  nadal obowiązuje pełna checklista `source-onboarding.md`.
- Przed włączeniem nowego źródła użyj `--dry-run` (offline CLI) lub
  `--dry-run`/testu workera i sprawdź, że nie powstały wiersze danych ani
  `network_import_runs` poza dozwolonym audytem.

## Worker GeoNames (miasta Europy)

```bash
WORKER_SOURCE=geonames-cities-europe \
  DATABASE_URL="$RF_NETWORK_WORKER_DATABASE_URL" \
  worker-runtime run --once
```

- `DATABASE_URL` musi być połączeniem `rf_network_worker` (rola runtime API
  nie ma zapisu do tabel `network_*`; API tylko czyta).
- Endpoint pochodzi z `source_catalog.bulk_source_url` (test/ops override) lub
  domyślnie z `https://download.geonames.org/export/dump/cities15000.zip`.
  Worker nie wymaga sekretów ani klucza API.
- Żądanie HTTP używa stabilnego, zredagowanego klucza
  `geonames:cities15000`, conditional GET/304, hasha treści i budżetu
  (jeden `reserve_budget` na run; twardy limit `MAX_REQUESTS_PER_RUN = 4`
  łącznie z retry).
- Parser czyta wyłącznie allowlistowane kolumny dumpu (0, 1, 2, 4, 5, 8, 14,
  17), odrzuca wiersze spoza `geo_countries.in_scope`, wymaga co najmniej
  500 poprawnych miast w scope (inaczej brak zapisu/prune) i zapisuje w
  jednej transakcji miasta + `PRIMARY` refy.
- Soft-delete dotyczy wyłącznie wierszy `network_cities` z
  `source_key='GEONAMES'`, nieobecnych w udanym pełnym snapshotcie; inne
  źródła i tabele pozostają nietknięte.

## Offline CLI `network-ref-import`

```text
network-ref-import --kind {cities,boundaries,facilities} \
  --source {GHSL_UCDB|OSM|EUROSTAT_GISCO|WIKIDATA} \
  --format {geojson|csv} --file <path> --dataset-name <name> \
  [--dataset-version <ver>] [--dry-run]
```

Przykłady (CLI czyta `DATABASE_URL` — use owner; `--dry-run` nie zapisuje
danych):

```bash
# GHSL UCDB — granice/urban centres (GeoJSON)
DATABASE_URL="$OWNER_DATABASE_URL" \
  cargo run --manifest-path backend/Cargo.toml -p worker-runtime --bin network-ref-import -- \
  --kind boundaries --source GHSL_UCDB --format geojson \
  --file <ghsl.geojson> --dataset-name ghsl-ucdb-r2024a --dataset-version R2024A

# Eurostat/GISCO — zaakceptowane warunki niekomercyjne (GeoJSON)
DATABASE_URL="$OWNER_DATABASE_URL" \
  cargo run --manifest-path backend/Cargo.toml -p worker-runtime --bin network-ref-import -- \
  --kind boundaries --source EUROSTAT_GISCO --format geojson \
  --file <gisco.geojson> --dataset-name gisco-nuts --dataset-version <ver>

# OSM — granice lub obiekty z building=data_center / building=data_centre (GeoJSON)
DATABASE_URL="$OWNER_DATABASE_URL" \
  cargo run --manifest-path backend/Cargo.toml -p worker-runtime --bin network-ref-import -- \
  --kind facilities --source OSM --format geojson \
  --file <osm-facilities.geojson> --dataset-name osm-datacenters-europe

# Wikidata — opcjonalne metadane miast (CSV, allowlista pól)
DATABASE_URL="$OWNER_DATABASE_URL" \
  cargo run --manifest-path backend/Cargo.toml -p worker-runtime --bin network-ref-import -- \
  --kind cities --source WIKIDATA --format csv \
  --file <wikidata-cities.csv> --dataset-name wikidata-city-metadata

# Pending/disabled albo test bez zapisu: jawny dry-run
DATABASE_URL="$OWNER_DATABASE_URL" \
  cargo run --manifest-path backend/Cargo.toml -p worker-runtime --bin network-ref-import -- \
  --kind boundaries --source GHSL_UCDB --format geojson \
  --file <ghsl.geojson> --dataset-name ghsl-ucdb-r2024a --dry-run
```

Uwaga: ustaw `DATABASE_URL="$OWNER_DATABASE_URL"` dla każdego wywołania CLI.
CLI **nie jest** częścią obrazu `worker-runtime` (`backend/Dockerfile.worker-runtime`
kopiuje wyłącznie `/app/worker-runtime`): uruchom je z checkoutu na hoście
operatorskim poleceniem `(cd backend && cargo run -p worker-runtime --bin network-ref-import -- …)`
albo zbuduj `(cd backend && cargo build --release -p worker-runtime --bin network-ref-import)`
i skopiuj binarkę `network-ref-import` do jednorazowego kontenera/zadania z
owner `DATABASE_URL`.

- `--format csv` obsługuje wyłącznie `--kind cities`. Pierwszy wiersz jest
  nagłówkiem (nazwy kolumn trimowane i porównywane bez wielkości liter;
  kolejność kolumn nie ma znaczenia, duplikaty nazw — pierwsza wygrywa,
  nieznane/extra kolumny są ignorowane). **Wymagane w nagłówku** są wszystkie:
  `external_id`, `name`, `country_code`, `latitude`, `longitude`, `population`,
  `population_year`, `timezone` (brak którejkolwiek = błąd
  `missing required csv column <nazwa>`). **Opcjonalna** jest tylko kolumna
  `city_ref`. Wartości `population`, `population_year`, `timezone` i
  `city_ref` mogą być puste (puste = brak wartości); `external_id`, `name`,
  `country_code`, `latitude`, `longitude` muszą być niepuste i poprawne.
  Granice i obiekty wymagają `--format geojson` (`FeatureCollection`). Dla OSM obiekty rozpoznawane są po tagach `building=data_center` oraz
  `building=data_centre` (także zagnieżdżone `tags.building`); operator jest
  mapowany przez allowlistę operatorów (domyślny typ `OTHER`, rola `NETWORK`).
- **GeoPackage** trzeba najpierw przekonwertować do GeoJSON **poza
  zależnościami projektu**, np. `ogr2ogr -f GeoJSON out.geojson in.gpkg`.
- `--kind cities` przyjmuje miasta (CSV lub GeoJSON); `--kind boundaries`
  granice; `--kind facilities` obiekty/operatorów. Wszystkie zapisy są
  ograniczone do zakresu Europy (`geo_countries.in_scope`) i allowlistowanych
  pól; nieznane właściwości (w tym e-maile, telefony, kontakty, notatki,
  adresy, IP) są ignorowane.
- `--dry-run` waliduje plik i bramkę źródła, wypisuje podsumowanie JSON i nie
  zapisuje danych ani `network_import_runs`; jest dozwolony również dla
  źródeł pending/disabled/rejected (np. by sprawdzić wejście przed zgodą).
- Każde nowe źródło HTTP (worker lub CLI) musi przejść politykę
  [`worker-http-cache.md`](worker-http-cache.md) i skrypt
  `scripts/tests/check-worker-cache-policy.sh` (self-test + pełny skan w CI):
  stabilne zredagowane klucze per żądanie, conditional GET/304/hash skip,
  jedno `reserve_budget` na run + jawny `RequestCap` (albo udokumentowany
  budżet per request), `record_request_error`/`record_error` na każdej
  ścieżce, brak body/sekretów w `fetch_cache`. Wyjątki wyłącznie z allowlisty:
  offline CLI (`network-history-snapshot`, `network-ref-import`,
  `network-*-import`), DB-only `bts-matcher`, manual blob `repeaterbook`,
  strumień TCP APRS, SondeHub MQTT/WSS + presigned no-cache (redakcja i
  limiter), `watchdog-bot`; OSM Overpass POST bez nagłówków warunkowych, ale
  z hashem/kluczem/budżetem; UKE broadcast z per-run capem 2.
- Poza dry-run źródło musi być `approved` + `enabled`; w przeciwnym razie CLI
  kończy się błędem `source gate blocked: <KEY>` (exit 1) i nie zapisuje
  żadnych wierszy.
- Zapis odbywa się w jednej transakcji: `network_import_runs` `RUNNING` →
  upsert rekordów/refów → `SUCCEEDED` z `file_sha256` i sanitizowanymi
  `record_counts`; błąd wycofuje transakcję.
- Soft-delete obejmuje wyłącznie wiersze własnego źródła (`source_key`)
  nieobecne w nowym pełnym zbiorze, z rosnącym `fetched_at`; nie rusza
  `network_sites`, `stations`, `external_sites`, `admin_boundaries` ani
  `city_centroids`.

## Worker PeeringDB (`c13-peeringdb`)

```bash
WORKER_SOURCE=c13-peeringdb \
  DATABASE_URL="$RF_NETWORK_WORKER_DATABASE_URL" \
  worker-runtime run --once
```

- Snapshoty: dziewięć oficjalnych obiektów dziennych
  `https://public.peeringdb.com/{fac,ix,org,net,carrier,netfac,netixlan,carrierfac,ixfac}-0.json`.
  Brak klucza API i sekretów. Nie używaj endpointów API PeeringDB poza
  oficjalnymi snapshotami.
- Fallback offline po eksporcie `peeringdb-py`: ustaw
  `PEERINGDB_SNAPSHOT_DIR=/ścieżka` z plikami `{obiekt}-0.json` (te same
  dziewięć nazw). Worker czyta tylko pliki lokalne i nigdy nie spada
  automatycznie na API.
- Każdy obiekt ma zredagowany klucz `peeringdb:{object}:0`, conditional GET
  z walidatorami, hash treści i osobny wpis `fetch_cache`. Run rezerwuje
  jeden budżet (`reserve_budget`) i ma twardy limit
  `MAX_REQUESTS_PER_RUN = 27` (9 obiektów × 3 próby).
- Wszystkie obiekty są walidowane i zapisywane atomowo w jednej transakcji;
  błąd któregokolwiek obiektu nie częściowo zapisuje danych ani nie wykonuje
  soft-delete; walidatory są utrwalane dopiero po commicie
  (`verify_snapshot_fail_atomic`).
- Pola są allowlistowane: publiczne dane biznesowe obiektów/operatorów,
  w tym `net.info_traffic`, `net.info_scope`, `net.info_types`,
  `net.info_prefixes4`, `net.info_prefixes6` oraz
  `netixlan.speed`/`operational`/`is_rs_peer`. Odrzucane/nieczytane są
  kontakty, e-maile, telefony, osoby kontaktowe, notatki, adresy, adresy IP,
  identyfikatory routerów i `raw`.
- Soft-delete dotyczy tylko `PEERINGDB` wierszy nieobecnych w kompletnym
  udanym snapshotcie (operatory, obiekty, IXP, relacje).
- AUP PeeringDB: użycie badawcze/niekomercyjne, atrybucja `PeeringDB`, brak
  bulk pass-on. Nie udostępniaj danych w hurtowym eksporcie.

### Snapshoty, które trzeba zweryfikować przed włączeniem

- PeeringDB: dziewięć plików musi zawierać się w limicie rozmiaru/odpowiedzi
  i przejść walidację; brak choćby jednego obiektu = brak commita.
- GeoNames: pełny ZIP musi być poprawnym archiwum z `cities15000.txt`,
  a wynik w scope ≥ 500 miast; krótki/uszkodzony snapshot nie kasuje
  poprzednich miast.
- CLI: duplikaty ID w pliku są pomijane (`skipped`), a niepoprawne wiersze lub
  niepoprawna geometria (`invalid_geometry`) są odrzucane jako `rejected`/
  `errors` — takie wywołanie kończy się `SUCCEEDED` z licznikami
  `accepted`/`rejected`/`skipped`/`deactivated`; tylko fatalne błędy
  parsowania/nagłówka (np. `missing required csv column …`, uszkodzony
  GeoJSON/CSV) lub błąd zapisu/DB wycofują transakcję i powodują `FAILED`
  (CLI zapisuje `FAILED` tylko gdy źródło jest approved; dla bramki
  zablokowanej nie powstaje żaden wiersz).

## Deklarowana pojemność portów IXP (PeeringDB)

Dane o pojemności IXP są **deklarowane (self-reported)** przez sieci w
PeeringDB i **nie są zmierzonym ruchem ani pojemnością tras backbone**.
API i MVT zwracają wyłącznie liczbowe pola deklarowane/operacyjne
(`declared_*`/`operational_*`) i nie zawierają tekstu noty; UI, popupy mapy i
legendy renderują wymaganą notę:

> Deklarowana pojemność portów IXP (PeeringDB, samodzielnie zgłaszana) — nie
> jest zmierzonym ruchem ani pojemnością tras backbone.

- `network_operators` przechowuje z `net`: `info_traffic` (klasa ruchu),
  `info_scope` (zasięg), `info_types` (typy sieci), `info_prefixes4`,
  `info_prefixes6`. Dozwolone wartości `info_traffic` (18 klas) i
  `info_scope` (10 wartości) są ograniczone constraintami i walidowane
  filtrami `traffic_class`/`scope`.
- `network_ixp_members` łączy IXP z operatorem i przechowuje zagregowane
  deklaracje z `netixlan`: liczbę portów (`port_count`,
  `operational_port_count`, `rs_peer_port_count`) oraz prędkości
  (`declared_speed_mbps`, `operational_speed_mbps`), z ograniczeniami
  nieujemności i kolejności (`operational_port_count <= port_count`,
  `rs_peer_port_count <= port_count`,
  `operational_speed_mbps <= declared_speed_mbps`). Brak IP/UUID/raw.
- Agregaty w API/MVT liczą wyłącznie aktywne, zatwierdzone i włączone
  wiersze źródła `PEERINGDB` (bramka źródła stosowana do każdego złączenia):
  sumy deklarowanych/operacyjnych prędkości i portów oraz portów RS peer.
- Filtry: `traffic_class` dopasowuje `info_traffic` (kanoniczna wartość,
  walidacja 400 dla nieznanej), `scope` dopasowuje `info_scope` (walidacja
  400). Wyszukiwanie operatorów/IXP/obiektów i MVT nie zwraca `info_traffic`
  jako surowego pomiaru — tylko sklasyfikowaną etykietę i deklarowane
  wartości.
- Pola w API/MVT: `declared_ixp_speed_mbps`, `operational_ixp_speed_mbps`,
  `declared_ixp_port_count` (analityka i MVT), a w obiektach/IXP:
  `declared_speed_mbps`, `operational_speed_mbps`, `declared_port_count`,
  `operational_port_count`, `rs_peer_port_count`. Wartości nigdy nie są
  opisywane jako zmierzone.

## Analityka sieci i katalog źródeł

- **`GET /api/v1/analytics/network` (`traffic_class` additive-only):** filtr
  `country` zawęża wszystkie agregaty, natomiast `traffic_class` zawęża
  **wyłącznie** breakdown `traffic_classes`; `totals`, `by_country`,
  `top_cities` oraz `by_source`/`freshness` go ignorują. Nieznana wartość
  `traffic_class` zwraca 400.
- **Bramka backbone (`/api/v1/analytics/network/backbone`):** `gated=true`
  wtedy, gdy żadne źródło zbioru backbone nie jest approved+enabled (z
  wymaganą zgodą). Zbiór źródeł jest wyliczany dynamicznie z wszystkich
  `source_key` obecnych w `network_routes`, `network_landing_points`,
  `network_route_segments` i `network_route_landings`, plus znane scaffoldowe
  klucze bez danych (`OSM`, `EMODNET_HA`, `WIKIDATA`, `OPEN_FIBRE_DATA`), więc
  nowe źródło w dowolnej z tych tabel nie omija bramki. Każde źródło w tym
  zbiorze z `enabled=true` i `license_status='approved'` (plus zgoda gdy
  wymagana), nawet z zerem danych, ustawia `gated=false`.
- **`/network/sources` — `record_count` próbek IXP traffic:** licznik wierszy
  `network_ixp_traffic_samples` używa wspólnego predykatu dopuszczalności
  źródeł IXP traffic: `PCH_IXP_DIRECTORY` (approved+enabled; liczone są
  wyłącznie aktywne próbki `PUBLIC_STATS`) oraz `IXP_TRAFFIC_OPTIONAL` tylko
  przy `consent_required=true` i niepustym `consent_reference` +
  `consent_date`; źródła tymczasowe również wymagają pisemnego dowodu zgody.
  Generyczne źródła bez takiego dowodu (np. `OONI`) są wykluczone z
  `record_count` próbek IXP. `data_available` źródła nadal wymaga
  `record_count > 0`.

## RODO, minimalizacja i retencja

- Zapisujemy wyłącznie publiczne dane biznesowe/obiektowe: nazwy, typy,
  statusy, lokalizacje przybliżone/publiczne, populację, kody krajów,
  deklarowane parametry i geometrie granic/obiektów.
- **Nie przechowujemy ani nie zwracamy**: e-maili, telefonów, osób
  kontaktowych/POC, notatek, adresów, adresów IP, surowych payloadów `raw`,
  identyfikatorów wewnętrznych routerów ani danych osobowych. Kolumny
  zakazane są nieobecne w schemacie i sprawdzane testami
  `information_schema`.
- Brak `raw` w tabelach sieciowych, API, MVT, UI, cache HTTP i eksportach.
  `fetch_cache` przechowuje wyłącznie metadane (walidatory, hash, status,
  czasy, `next_allowed_at`), nigdy ciało odpowiedzi ani sekrety.
- Retencja: wiersze są soft-deletowane (`active=false`) wyłącznie dla
  własnego źródła, gdy znikną z pełnego udanego snapshotu; tabele pozostają
  audytowalne. `network_import_runs` przechowuje sanitizowane liczniki i
  `file_sha256`.
- Wiersze/dane źródeł pending/disabled nigdy nie są wyświetlane, ale samo
  źródło pozostaje widoczne w katalogu i UI (np. `/network` → Źródła) jako
  „Oczekuje na zgodę”/„Brak danych”; brakujące przybliżone współrzędne
  pozostają `NULL` i nigdy nie są fabrykowane ani mapowane.

## Rozwiązywanie problemów

- **`source gate blocked: <KEY>`** — źródło nie jest `approved` + `enabled`.
  Sprawdź `SELECT key, enabled, license_status, consent_required FROM
  source_catalog WHERE key = '<KEY>'`; dla `consent_required=true` upewnij
  się, że `consent_reference`/`consent_date` są uzupełnione. Nie omijaj
  bramki w kodzie.
- **Brak danych w API/MVT mimo wierszy w bazie** — źródło wyłączone/pending
  albo wiersze `active=false`; sprawdź bramkę i `network_import_runs`/
  `source_freshness`.
- **`as_of` zwraca 400** — warstwa sieciowa jest current-only; usuń parametr
  `as_of`. Dla mapy historycznej warstwy sieciowe są ukryte.
- **`--dry-run` nic nie zapisuje** — to zamierzone; sprawdź podsumowanie
  JSON i dopiero potem uruchom bez flagi na źródle approved+enabled.
- **PeeringDB: brak snapshotu / błąd parsowania** — sprawdź, czy
  `PEERINGDB_SNAPSHOT_DIR` zawiera wszystkie dziewięć plików
  `{obiekt}-0.json`; w trybie online sprawdź dostępność
  `https://public.peeringdb.com/...` i `fetch_cache` (klucze
  `peeringdb:{object}:0`, bez URL-i). Nie zwiększaj limitu 27 żądań/run.
- **GeoNames: zbyt mało miast** — dump mógł być przycięty lub `in_scope`
  się zmienił; worker nie wykona prune ani zapisu niekompletnego snapshotu.
  Sprawdź `geo_countries.in_scope`.
- **Nowy moduł HTTP bez cache** — `scripts/tests/check-worker-cache-policy.sh`
  musi przejść; nie dodawaj wyjątku bez wpisu w allowliście i tabeli w
  [`worker-http-cache.md`](worker-http-cache.md).
- **Brak uprawnień do tabel `network_*`** — API ma tylko `SELECT`; worker/CLI
  wymaga ownera (`DATABASE_URL`/`OWNER_DATABASE_URL`). Po migracjach uruchom
  `./scripts/bootstrap-db-roles.sh` i `./scripts/check-db-roles.sh`.

## Wave 7 (migracja `0063`, schema 63) — rozszerzenia warstwy sieciowej

Wave 7 rozwija ten sam model źródeł i bramek o trasy/kable/landingi,
przepustowość (PeeringDB/World Bank/ITU/M-Lab/Ookla), logiczny routing BGP,
awarie/ruch IXP, pokrycie krajowe, energię/kontekst obiektów, historię/trendy/
watchlisty i korektę administracyjną. Te same zasady obowiązują: brak
scrapingu/realnych danych w repo, source gate `enabled AND license_status=
'approved'` + zgoda dla `consent_required=true`, current-only API/MVT (poza
jawną historią `from`/`to`), brak `raw`/PII, soft-delete tylko własnego
źródła, audyt `network_import_runs`. Migracja `0063_network_backbone.sql`
dodaje 22 tabele, 21 sekwencji, seedy (16 nowych approved+enabled, 39
przywróconych disabled, 5 workerów) i granty; szczegóły:
[`deploy/db/README.md`](../../deploy/db/README.md).

Powiązane runbooki Wave 7:

- [`network-routes.md`](network-routes.md) — OSM/EMODnet/HELCOM/Wikidata/OFDS,
  `network-route-import`, geometria przybliżona, external landings.
- [`network-bandwidth.md`](network-bandwidth.md) — PeeringDB declared,
  `ITU_DATAHUB_BANDWIDTH` / `WORLD_BANK_BANDWIDTH` (archiwum 2000–2008,
  worker `worldbank-bandwidth` wycofany), M-Lab/Ookla offline,
  `network-bandwidth-import`/`network-performance-import`.
- [`network-routing.md`](network-routing.md) — RouteViews offline
  `network-routing-import`, logika BGP, źródła warunkowe RIPE/RPKI/CAIDA.
- [`network-outages.md`](network-outages.md) — `cloudflare-radar`, OONI,
  PCH IXP Directory, IODA/IXP_TRAFFIC_OPTIONAL/ISOC_PULSE,
  `network-ooni-import`/`network-ixp-traffic-import`.
- [`network-coverage.md`](network-coverage.md) — paczki ARCEP/Ofcom/RTR/ANACOM,
  `network-coverage-import`, IT AGCOM backlog, OPENCELLID context, EU pending.
- [`network-facility-energy.md`](network-facility-energy.md) — energia/woda/
  kontekst, `network-facility-context-import`, EED/benchmarki/kontekst.
- [`network-history.md`](network-history.md) — `network-history-snapshot`,
  zmiany/trendy/watchlisty, alerty `NETWORK_CHANGE`.
- [`network-admin.md`](network-admin.md) — `/admin/network`, kuracya, eksporty,
  polityka wrażliwości i favorites.
- [`network-source-outreach.md`](network-source-outreach.md) — macierz dostępu/
  licencji/outreachu 39 przywróconych seedów, procedura enable i szablony.

## Powiązane dokumenty

- [`worker-http-cache.md`](worker-http-cache.md) — polityka cache HTTP,
  klucze, budżety, wyjątki i skrypt CI (w tym workery Wave 7).
- [`source-onboarding.md`](source-onboarding.md) — obowiązkowa lista
  kontrolna nowych źródeł, bramki `consent_required` i zasady PR.
- [`network-source-outreach.md`](network-source-outreach.md) — statusy
  przywróconych źródeł, outreach i procedura włączenia.
- [`deploy/coolify.md`](../../deploy/coolify.md) — wdrożenie workerów
  `geonames-cities-europe`, `c13-peeringdb`, Wave 7 (`osm-network-routes`,
  `emodnet-ha-cables`, `cloudflare-radar`,
  `network-history-snapshot`) oraz jednorazowe CLI.
- [`deploy/db/README.md`](../../deploy/db/README.md) — migracje 0060–0063,
  granty read-only i role.
- [`README.md`](../../README.md) — endpointy, UI `/network` i `/admin/network`,
  warstwy mapy, źródła i przegląd Wave 6/Wave 7.
