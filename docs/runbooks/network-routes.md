# Trasy światłowodowe, kable podmorskie i punkty lądowania

Ten runbook opisuje warstwę tras Wave 7: tabele `network_routes`,
`network_route_segments`, `network_route_landings`, `network_landing_points`,
workery `osm-network-routes` i `emodnet-ha-cables`, offline CLI
`network-route-import` (w tym HELCOM), API tras/landingów/łączności, MVT
`network_routes`/`network_landing_points`, warstwy mapy `fiber-routes`,
`submarine-cables`, `submarine-landings` i eksport. Polityka HTTP/cache:
[`worker-http-cache.md`](worker-http-cache.md); macierz źródeł:
[`network-source-outreach.md`](network-source-outreach.md); przepustowość:
[`network-bandwidth.md`](network-bandwidth.md).

## Źródła i licencje

| Źródło | Status | Licencja / atrybucja / dostęp | Zakres i nośnik |
| --- | --- | --- | --- |
| `OSM` | istniejący `approved+enabled`, `consent_required=false` | **ODbL 1.0** — `© OpenStreetMap contributors (https://www.openstreetmap.org/copyright)`; `https://www.openstreetmap.org/copyright` | Worker `osm-network-routes`: jedno zapytanie Overpass (bbox Europa `34.0,-25.0,72.0,45.0`), `way/relation["communication"="line"]` + `node/way/relation["telecom"="cable_landing_station"]`; allowlist tagów (14): `name,ref,operator,communication,location,submarine,seamark:type,seamark:cable_submarine:category,telecom,telecom:medium,capacity,construction,proposed,disused`; **bez `contact:*`, `phone`, `email`, `website`, osób, notatek i `raw`**. Overpass fair use: POST, UA `rf-platform-osm-network/0.1`, timeout 180 s, body ≤32 MiB, seed `daily_budget=50`, `refresh_interval_secs=3600`, `RequestCap` 3, cache hash/klucz per endpoint (brak nagłówków warunkowych dla POST). Nie scraping; duże dane przez Geofabrik → `network-route-import`. |
| `EMODNET_HA` | istniejący `approved+enabled` (kategoria `MARITIME`), `consent_required=false` | **CC BY 4.0**; `This data was downloaded from the EMODnet Portal (https://emodnet.ec.europa.eu/en/). Data originator per layer (EMODnet Human Activities).`; `https://emodnet.ec.europa.eu/en/terms-use-emodnet-online-services-data-and-data-products` | Worker `emodnet-ha-cables`: WFS `https://ows.emodnet-humanactivities.eu/wfs`, sześć warstw: `bshcontiscables` (DE BSH-CONTIS), `cicacables` (ES CICA), `shomcables` (FR SHOM), `sigcables` (FR SIGCables), `maltacables` (MT IOI-MOC), `ukfibrecables` (UK OGA). `count=100`/`startIndex`, `RequestCap` 360 (6×20×3), `daily_budget=50`, `refresh_interval_secs=3600`, klucze `emodnet_ha_cables:{layer}:page:{start_index}`, UA `rf-platform-emodnet-cables/0.1`, timeout 120 s, body ≤32 MiB. Fair use WFS; **wszystkie 6 warstw pobierane przed commit** — błąd dowolnej strony/warstwy = atomowy rollback, brak zapisu/prune/audytu, zachowanie poprzednich wierszy; partial failure nie kasuje danych. Tylko bezpieczne pola (12): `id,pipe_dtino,inspireid,name,pipe_name,desc_,operator,status,fluid,start_date,end_date,year`; kontakty/notatki/raw ignorowane. Atrybucja originatora per warstwa w UI/eksporcie. |
| `WIKIDATA` | `approved+enabled` | **CC0 1.0** — `Wikidata (https://www.wikidata.org/)` | Opcjonalne metadane tras/landingów offline CLI (JSON/GeoJSON/CSV); nie źródło geometrii; bez osób/kontaktów/notatek. |
| `HELCOM_CABLES` | `approved+enabled`, `consent_required=false` | **CC-BY (HELCOM data policy)** — cytowanie `HELCOM HOLAS 3 Dataset (2023) — Submarine cables HOLAS 3, HELCOM MADS`; `https://helcom.fi/baltic-sea-trends/data/data-policy/` | Offline CLI z HELCOM MADS/ArcGIS REST/WFS/zip (rekord HOLAS 3 „cables”: UUID `9026b43c-7da8-4a8f-8854-4a4dba50fb12`, potwierdzony przez ReMAP 2024) **wyłącznie Baltic Sea (2016–2021)** — nie zasięg globalny. Konwersja offline (np. `ogr2ogr`) do GeoJSON → `network-route-import --source HELCOM_CABLES --format geojson`. Tylko bezpieczne pola (name/type/status/start_year/end_year, bez notes/raw/kontaktów). |
| `OPEN_FIBRE_DATA` | `pending+disabled`, `consent_required=false` | Licencja **per zbiór/wydawca** (np. Licence Ouverte/ODbL) — weryfikacja w PR; OFDS `https://standard.ofds.info/en/latest/` | Po weryfikacji licencji konkretnego zbioru (np. ARCEP) włącz w PR; offline `network-route-import` z JSON/GeoJSON/CSV. Mapowanie OFDS: `span.capacity` (Gbit/s) → `capacity_gbps`, `fibreCount` → `fiber_pairs`; brak pola → NULL (nigdy nie szacuj). Brak danych w repo. |
| `EMODNET_HA` landing stations | istniejący `approved+enabled` po weryfikacji | Produkt „Cables — Landing Stations” `.gdb.zip`, metadane „Open and Free. No charge”, originator TeleGeography; `CONSENT` nie dotyczy | Tylko po weryfikacji metadanych i konwersji **offline** do GeoJSON → `network-route-import`. Nie scrapuj; nie dodawaj zależności GeoPackage (użyj `ogr2ogr`). |
| przywrócone źródła badawcze | `pending+disabled` / `approved+disabled`, bez danych/workerów/importów | Patrz [`network-source-outreach.md`](network-source-outreach.md) (TeleGeography, Infrapedia, Submarine Networks, ITU, IX-F/IXPDB, Data Center Map, katalogi komercyjne, OSPAR/ICES/UNEP-MAP, FCC, `IT_AGCOM_COVERAGE` itd.) | **Brak scrapingu i realnych danych w repo.** Po zgodzie/umowie/licencji opcjonalny offline import przez CLI po nowym adapterze w PR; nie przełączaj automatycznie statusów. `FCC_*` są US-only; OSPAR/ICES/UNEP-MAP nie mają potwierdzonej warstwy kabli (tylko kontekst po weryfikacji metadanych). |

Nie używaj starego repozytorium TeleGeography CC BY-NC-SA jako źródła
pierwotnego, nie scrapuj kafelków OpenInfraMap/Submarine Cable Map ani
portali komercyjnych. `OpenInfraMap`/`OpenGridWorks`/`PeeringDB viz` są
wpisami informacyjnymi bez seedu; kopie GitHub/Kaggle są `rejected as
primary`/comparison-only.

## Workery

```bash
# OSM/Overpass (Europe routes + landing stations; ODbL; rf_network_worker; no secrets)
WORKER_SOURCE=osm-network-routes DATABASE_URL="$RF_NETWORK_WORKER_DATABASE_URL" \
  worker-runtime run --once

# EMODnet Human Activities WFS (six cable layers; CC BY 4.0 originator per layer)
WORKER_SOURCE=emodnet-ha-cables DATABASE_URL="$RF_NETWORK_WORKER_DATABASE_URL" \
  worker-runtime run --once
```

- OSM: jeden budżet/run, `RequestCap` 3; POST bez nagłówków warunkowych,
  ale z kluczem `osm-network-routes:overpass:europe:{endpoint_alias}`,
  hashem treści i `record_*`; 200 z identycznym hashem = skip parse/upsert/
  prune; błąd = atomowy rollback, bez soft-delete. OSM landingi z
  `telecom=cable_landing_station` są zapisywane jako `EUROPE` tylko gdy
  znajdą aktywne gated miasto w promieniu **5 km** (niepasujące są pomijane
  i logowane — nigdy nie fabrykujemy `EXTERNAL`/kraju); segmenty dopasowują
  końce do aktywnego miasta/landingu w promieniu **15 km**; segment bez
  żadnego rozpoznanego końca jest pomijany; `cross_border` liczony po
  segmentach; soft-delete tylko `OSM`. Źródło gated przed HTTP.
- EMODnet: pobiera wszystkie strony/warstwy (`count=100`, `startIndex`),
  waliduje GeoJSON/FeatureCollection (HTML/XML odrzucane), dopiero po
  sukcesie wszystkich robi jedną transakcję upsert + prune + audyt
  (`network_import_runs(import_kind='ROUTES', dataset_name='emodnet-ha-cables')`)
  + odroczone cache success; 304/hash skip bez przepisywania wierszy;
  `file_sha256` = deterministyczny hash skonkatenowanych hashy stron
  (posortowane layer/page, ten sam dla 200/304/hash-skip); błędy per
  strona/warstwa → `record_error` i brak częściowych zapisów; `rfs_year` z
  `year` tylko 1950–2100; właściciele normalizowani (bez `@`/control, max 20,
  ≤200 znaków). Oba workery nie zapisują `network_sites`/`stations`/
  `external_sites`.

## Offline CLI `network-route-import`

```text
network-route-import --source <KEY> --format json|geojson|csv-dir \
  --file <PATH> --dataset-name <NAME> [--dataset-version <V>] [--dry-run]
```

- Czyta `DATABASE_URL` (owner/CLI; API ma SELECT-only). `--dry-run` waliduje
  plik, bramkę i endpointy (miasta/landingi w bazie read-only) bez zapisów i
  audytu; jest dozwolony dla istniejących źródeł pending/disabled.
- Poza dry-run źródło musi być `approved+enabled` (i kompletna zgoda gdy
  `consent_required=true`); inaczej `source gate blocked: <KEY>` (exit 1,
  zero zapisów). Błąd po zatwierdzeniu zapisuje `FAILED` z
  sanityzowanym błędem (URL/e-mail/hasła/sekret → `[redacted]`).
- Transakcja: `network_import_runs` (`import_kind='ROUTES'`, dataset, sha256,
  `record_counts {landing_points,routes,segments,route_landings,routes_with_capacity}`)
  → landingi → trasy → segmenty → route_landings → soft-delete. Hash pliku:
  bytes dla JSON/GeoJSON; dla `csv-dir` SHA-256 plików posortowanych po
  basename (nazwa + bajty).
- **JSON manifest:** obiekt z opcjonalnym `dataset_version`, wymaganymi
  `landing_points[]` i `routes[]`. Landing: `external_id,name,scope`
  (`EUROPE` domyślnie / `EXTERNAL`), `country_code` (EUROPE, wspierany
  `geo_countries`), `external_country_code`+`external_country_name`
  (EXTERNAL), `precision` (`EXACT_PUBLIC|APPROXIMATE|CITY|UNKNOWN`; wymaga
  parowania współrzędnych), `lat`/`lon` (tylko dla EXACT/APPROX), `city_ref`
  (opcjonalny, tylko EUROPE), `status`. Route: `external_id,name,route_type`
  (`TERRESTRIAL_FIBER|SUBMARINE_CABLE`), `status` (`ACTIVE|PLANNED|
  UNDER_CONSTRUCTION|DECOMMISSIONED|UNKNOWN`), `cross_border?`, `owners[]`
  (max 20, 1–200 znaków, bez `@`/control; tylko nazwy firm), `length_km?`,
  `capacity_gbps?`, `fiber_pairs?` (1–32767), `rfs_year?` (1950–2100),
  `confidence` (`HIGH|MEDIUM|LOW|UNKNOWN`), `landings[]` (refy ID), `segments[]`.
  Segment: `external_id?`, `from`/`to` `{kind:"city"|"landing", ref}`,
  `geometry?` (LineString [lon,lat], wymaga `geometry_kind`
  `SOURCE_GEOMETRY|SIMPLIFIED_GEOMETRY` i `is_approximate:false`),
  albo brak geometrii wymaga `geometry_kind` `STRAIGHT_APPROX|CURVED_APPROX`
  i `is_approximate:true` (współrzędne końców muszą istnieć — inaczej
  `missing_endpoint_geometry`), `confidence`.
- **GeoJSON:** `FeatureCollection` tras z geometrią `LineString`/
  `MultiLineString` w EPSG:4326 (`[lon,lat]`); właściwości:
  `external_id,name,route_type,status,cross_border?,owners` (tablica stringów
  lub string rozdzielony `;`; brak = pusta lista), `length_km?,
  capacity_gbps?,fiber_pairs?,rfs_year?,confidence?,landings?,from_city?,
  to_city?,geometry_kind?` (`SOURCE_GEOMETRY` domyślnie/
  `SIMPLIFIED_GEOMETRY`; `is_approximate:true` odrzucane, bo geometria jest
  źródłowa). Nieznane/contact/raw właściwości są ignorowane. MultiLineString
  dzielony na segmenty `<external_id>:<i>`. Parser GeoJSON nie tworzy
  landingów (użyj manifestu/CSV-dir); endpointy `from_city`/`to_city` muszą
  istnieć w aktywnych gated miastach.
- **CSV-dir** (`--file <dir>`): trzy pliki z dokładnymi nagłówkami:
  - `landing_points.csv`: `external_id,name,country_code,latitude,longitude,precision,city_ref,status` (scope wyłącznie EUROPE);
  - `routes.csv`: `external_id,name,route_type,status,cross_border,owners,length_km,capacity_gbps,fiber_pairs,rfs_year,confidence,landings` (`owners`/`landings` rozdzielone `;`);
  - `segments.csv`: `route_external_id,external_id,from_kind,from_ref,to_kind,to_ref,geometry_kind,geometry_json,is_approximate,confidence` (`geometry_json` to JSON-owy obiekt GeoJSON `LineString` w cudzysłowach CSV, np. `"{""type"":""LineString"",""coordinates"":[[21.0,52.0],[20.0,52.1]]}"`; puste = brak geometrii i wtedy wymagane `STRAIGHT_APPROX`/`CURVED_APPROX` + `is_approximate=true`).
- **Rozwiązywanie:** `city_ref` przez aktywne `network_cities.city_key` lub
  aktywne `network_city_external_refs(ref_type='CITY')`; fallback: najbliższe
  aktywne miasto w tym samym kraju ≤25 km (tylko przy lat/lon); landingi
  manifestu/DB muszą istnieć aktywnie (inaczej `unknown_landing`/`unknown_city`,
  rollback); EXTERNAL landing ma `country_code=NULL`, `city_id=NULL`;
  `location_precision=EXACT_PUBLIC/APPROXIMATE` z lat/lon, `CITY/UNKNOWN` z
  `location=NULL` (nigdy nie kopiujemy punktu miasta). `owners` i metryki
  tylko z danych; brak → NULL (UI „Brak danych”).
- **Geometria i przybliżenie:** `SOURCE_GEOMETRY`/`SIMPLIFIED_GEOMETRY` mają
  `is_approximate=false` i nie są mylone z przybliżeniem; `STRAIGHT_APPROX`/
  `CURVED_APPROX` mają `is_approximate=true`, są rysowane linią przerywaną i
  mają ostrzeżenie **`Trasa przybliżona — połączenie miasto–miasto, nie dokładny przebieg kabla.`**
  Geometria źródłowa jest walidowana i upraszczana (`validate_coordinates`/
  `simplify_for_import`; >5000 punktów po uproszczeniu →
  `geometry_too_large`); brak geometrii wymaga endpointów i jest jawnie
  przybliżeniem — bez fabrykowania.
- **Soft-delete:** tylko `source_key` bieżącego importu i starsze
  `fetched_at`: trasy, segmenty (w tym wymienione na aktywnej trasie),
  route_landings nieaktywnych tras; landingi nieobecne w manifeście są
  dezaktywowane, z wyjątkiem tych nadal wskazywanych przez aktywne trasy
  źródła (przez route_landings lub segmenty). Inne źródła i tabele nietknięte.
- **Global scope:** `scope='EXTERNAL'` dla transkontynentalnych punktów
  lądowania poza `geo_countries`, tylko przy trasie `SUBMARINE_CABLE` z
  europejskim końcem; domyślnie `scope=EUROPE`; API/UI/mapa pokazują etykietę
  **`Punkt zewnętrzny poza Europą`** i nie fabrykują lokalizacji.

Przykłady:

```bash
DATABASE_URL="$OWNER_DATABASE_URL" network-route-import \
  --source OSM --format json --file test-routes.json \
  --dataset-name test-routes --dry-run

DATABASE_URL="$OWNER_DATABASE_URL" network-route-import \
  --source OSM --format geojson --file test-routes.geojson \
  --dataset-name test-routes-geojson --dry-run

DATABASE_URL="$OWNER_DATABASE_URL" network-route-import \
  --source OSM --format csv-dir --file ./test-csv-dir \
  --dataset-name test-routes-csv --dry-run

# HELCOM po offline konwersji MADS/ArcGIS/WFS/zip → GeoJSON (tylko Baltic)
DATABASE_URL="$OWNER_DATABASE_URL" network-route-import \
  --source HELCOM_CABLES --format geojson --file helcom_cables.geojson \
  --dataset-name helcom-holas3 --dry-run
```

Włączenie `OPEN_FIBRE_DATA` po weryfikacji licencji konkretnego zbioru:
w nowej migracji `UPDATE source_catalog SET license_status='approved',
enabled=true WHERE key='OPEN_FIBRE_DATA'` (bez `consent_reference` bo
`consent_required=false`), uzupełnij `license`/`attribution`/`privacy_review`
dla zbioru, dodaj wpis licencji/atrybucji zbioru w PR, syntetyczne fixture i
test bramki, następnie import CLI (najpierw `--dry-run`). Ten sam schemat
dotyczy `HELCOM_CABLES` (już włączony) — bez realnych danych w repo.

## API i MVT

| Metoda | Ścieżka | Zakres i parametry |
| --- | --- | --- |
| `GET` | `/api/infra/v1/network/routes` | `Page<NetworkRouteSummary>`; filtry `country`, `route_type`, `status`, `owner`, `cross_border`, `year`, `source`, `bbox`, `q`, `limit` (1–200, domyślnie 50), `offset`; sort `normalized_name ASC, id ASC`. Zawiera `has_approximate_segments`, gated liczniki segmentów/landingów, znaną długość/pojemność tylko z danych (NULL gdy brak). |
| `GET` | `/api/infra/v1/network/routes/{id}` | `NetworkRouteDetail`: max 100 segmentów (uporządkowane `id`, GeoJSON bez nadmiernego upraszczania) i max 100 landingów, atrybucja źródła (`source_key,license,attribution,terms_url`), metryki źródłowe; `404` brak/nieaktywna/zgated. `route_type`, `status`, `geometry_kind`, `confidence`, `is_approximate`, `owners`, `capacity_gbps`/`fiber_pairs`/`length_km`/`rfs_year` wyłącznie z danych. |
| `GET` | `/api/infra/v1/network/landings` | `Page<NetworkLandingPointSummary>`; `scope` `EUROPE` (domyślnie)/`EXTERNAL`/`ALL`; `external_country` tylko EXTERNAL/ALL, `city_id` tylko EUROPE; filtry `country`, `status`, `source`, `bbox`, `q`, `limit`, `offset`; sort `name ASC, id ASC`; `lat/lon` wyłącznie z `location`, null gdy brak; `scope`, `external_country_code`, `external_country_name`, `location_precision`. |
| `GET` | `/api/infra/v1/network/cities/{id}/connectivity` | `CityConnectivityResponse`: aktywne gated miasto; bezpośrednie aktywne gated segmenty przez miasto lub jego gated landingi, `is_approximate`, sort `route_name,route_id,segment_id`, limit 200; `404` brak/nieaktywne/zgated. |
| `GET` | `/api/v1/analytics/network/backbone?country=&route_type=&status=` | `NetworkBackboneAnalyticsResponse {generated_at,gated,totals,known_length_km,by_country,by_status,by_type,top_owners,by_source,freshness}`. `gated=true` gdy żadne źródło backbone nie jest approved+enabled (zbiór wyliczany z wszystkich `source_key` w `network_routes`/`network_landing_points`/`network_route_segments`/`network_route_landings` plus scaffoldowe `OSM`/`EMODNET_HA`/`WIKIDATA`/`OPEN_FIBRE_DATA`; 200 z zerami, `known_length_km:null`). `totals`: `routes,active_routes,cross_border,submarine,terrestrial,landing_points,segments,approximate_segments`; `known_length_km` = suma tylko znanych długości; `by_country` top 50, `top_owners` top 20, `by_status`/`by_type`. **Brak pól capacity/latency i bez sumowania niepełnej pojemności.** |

Wszystkie endpointy: sesja wymagana (401), **current-only** (`as_of` → 400
`as_of is not supported for current data`), source-gated dla każdej tabeli
źródła (również segmentów/relacji), `Cache-Control: no-store`, GET bez CSRF,
błędy `{error:{code,message}}`. Brak `raw`/kontaktów/PII/owners z `@`.
Kuracya admina (suppress/merge/approx) jest stosowana także tutaj.

**MVT:**

- `GET /api/v1/map/tiles/network_routes/{z}/{x}/{y}.mvt` — current-only,
  **minzoom 2**, limit 5000, source-gated dla trasy i segmentu; simplify
  `0.05` (z≤5)/`0.01` (z≤8)/`0.002`; properties: `route_id,segment_id,name,
  route_type,status,cross_border,is_approximate,geometry_kind,confidence,
  owners,capacity_gbps,fiber_pairs`. `as_of`/`category`/`source` → 400.
- `GET /api/v1/map/tiles/network_landing_points/{z}/{x}/{y}.mvt` —
  current-only, **minzoom 4**, limit 2000, source-gated, tylko
  `location IS NOT NULL`; properties: `landing_id,name,scope,country_code,
  external_country_code,city_name,location_precision,status`; EXTERNAL ma
  `country_code=NULL` i `external_country_code`; brak fabrykowania
  współrzędnych.

Frontend (`/map`): warstwy `fiber-routes`, `submarine-cables`,
`submarine-landings` (domyślnie wyłączone, current-only; ukryte w `as_of`);
linia przerywana = przybliżenie; style lądowań z pierścieniem dla
`EXTERNAL`/`EXACT_PUBLIC`; popupy z notą precyzji i ostrzeżeniem
przybliżenia; legendy i atrybucje (OSM ODbL, EMODnet CC BY 4.0 + originator,
Wikidata CC0, HELCOM HOLAS 3 CC-BY; `OPEN_FIBRE_DATA` jako pending note).
Eksport mapy PNG (`rf-map-YYYYMMDD.png`) i eksport CSV/GeoJSON admina są
opisane w [`network-admin.md`](network-admin.md).

## RODO, zakres i troubleshooting

- Zapisujemy wyłącznie publiczne dane biznesowe/obiektowe i geometrie tras/
  landingów. Brak `raw`, kontaktów, osób, adresów, postcode, IP, UUID,
  danych osobowych. `owners` to nazwy firm (max 20, bez `@`/control).
- Zakres niekomercyjny/badawczy; brak scrapingu; Overpass/WFS fair use
  (User-Agent, budżet, backoff 429, `Retry-After`, brak pobierania świata w
  jednym zapytaniu aplikacji; duże dane przez CLI/Geofabrik).
- **`source gate blocked: <KEY>`** — sprawdź `source_catalog`
  (`enabled`, `license_status`, `consent_*`); nie omijaj bramki.
- **Brak tras/landingów w API/MVT mimo wierszy** — źródło wyłączone/pending,
  `active=false` albo reguła kuracyjna SUPPRESS/MERGE/APPROXIMATE; sprawdź
  `network_import_runs` i `/admin/network`.
- **OSM: brak landinga** — brak aktywnego gated miasta w promieniu 5 km;
  landing jest pomijany (nie fabrykujemy kraju). Zwiększ pokrycie miast
  (GeoNames/GHSL/GISCO) zamiast omijać zasadę.
- **EMODnet: częściowa awaria** — brak commitu/prune i brak nowych walidatorów
  cache; ponowny run po usunięciu przyczyny pobiera zmienione warstwy i
  przycina nieaktualne wiersze.
- **CLI: `unknown_city`/`unknown_landing`/`missing_endpoint_geometry`** —
  dodaj brakujące aktywne miasto/landing lub poprawną geometrię/koordynaty
  końców; nie fabrykuj. `geometry_too_large` — uprość geometrię offline.
- **`as_of` 400** — warstwa tras jest current-only; usuń parametr. Dla
  historii użyj [`network-history.md`](network-history.md).
- **`--dry-run` nic nie zapisuje** — to zamierzone; sprawdź JSON summary i
  uruchom bez `--dry-run` na źródle approved+enabled.
- **Testy/CLI:** `(cd backend && cargo test -p worker-runtime --test osm_network_routes
  --test emodnet_cables --test network_routes_import)`; ignored DB z
  `DATABASE_URL` (`--test-threads=1`); `(cd backend && cargo test -p api-server --test
  network_routes_schema --test network_routes_api --test network_routes_gate
  --test network_routes_tiles --test network_backbone_analytics -- --ignored)`;
  `./scripts/tests/check-worker-cache-policy.sh`. Wszystkie fixture
  syntetyczne; brak prawdziwych danych/sekretów.
