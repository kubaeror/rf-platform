# Przepustowość i wydajność — PeeringDB, World Bank/ITU, M-Lab i Ookla

Ten runbook opisuje warstwę przepustowości/wydajności Wave 7: tabele
`network_country_bandwidth`, `network_performance_samples` (oraz istniejące
`network_ixp_members`), worker `worldbank-bandwidth`, offline CLI
`network-bandwidth-import` i `network-performance-import`, endpoint
`/api/v1/analytics/network/bandwidth`, zakładkę `/network?tab=bandwidth`
(**Przepustowość**) i MVT `network_performance`. Polityka HTTP/cache:
[`worker-http-cache.md`](worker-http-cache.md); macierz źródeł:
[`network-source-outreach.md`](network-source-outreach.md).

## Cztery rozdzielone pojęcia (nigdy nie mieszać)

1. **Deklarowana pojemność portów IXP** — `PEERINGDB`, self-reported
   (`netixlan.speed`/`operational`/`is_rs_peer` w `network_ixp_members`);
   etykieta **„Deklarowana pojemność portów IXP (PeeringDB, samodzielnie
   zgłaszana) — nie jest zmierzonym ruchem ani pojemnością tras backbone.”**
2. **Międzynarodowa przepustowość krajowa** — `WORLD_BANK_BANDWIDTH`, ITU via
   World Bank, roczna: `IT.NET.BNDW` (Mbps) i `IT.NET.BNDW.PC`
   (bps/użytkownika). Nie jest pomiarem last-mile ani pojedynczej trasy.
3. **Zmierzona wydajność last-mile** — `MLAB_NDT` (CC0 1.0) i `OOKLA_OPEN`
   (CC BY-NC-SA 4.0) — osobne próbki kraj/miasto/operator/okres, ≥100 próbek;
   metodologie i okresy się różnią; nie są pojemnością backbone.
4. **Deklarowana przepustowość tras** — `network_routes.capacity_gbps`/
   `fiber_pairs` wyłącznie z pól źródłowych (np. OFDS `span.capacity`/
   `fibreCount`), UI „Deklarowana przepustowość (dane źródłowe)”/„Brak
   danych”; patrz [`network-routes.md`](network-routes.md).

API/UI/MVT nigdy nie sumują ani nie uzupełniają brakujących danych z innego
źródła; każda sekcja ma własną flagę dostępności i jednostkę. Brak danych ≠ 0.

## Źródła i licencje

| Źródło | Status | Licencja / warunki / dostęp | Import i ograniczenia |
| --- | --- | --- | --- |
| `PEERINGDB` | `approved+enabled`, `consent_required=false` | **PeeringDB AUP** — badania/analiza Internetu, wyłącznie niekomercyjnie, atrybucja `PeeringDB`, **brak bulk pass-on**; `https://www.peeringdb.com/aup` | Worker `c13-peeringdb` (Wave 6) z oficjalnych snapshotów; `network_ixp_members`/`network_ixps`; deklarowana pojemność/porty; bez IP/kontaktów/raw. Etykieta „Deklarowana pojemność portów IXP (PeeringDB, samodzielnie zgłaszana)”. |
| `WORLD_BANK_BANDWIDTH` | `approved+enabled`, `consent_required=false` | **CC BY 4.0** (World Bank Open Data, Terms of Use for Datasets; źródło wskaźnika ITU); atrybucja `International Telecommunication Union (ITU) via World Bank Open Data (CC BY 4.0)`; `https://www.worldbank.org/en/about/legal/terms-of-use-for-datasets` | Worker `worldbank-bandwidth`: API v2 `https://api.worldbank.org/v2/country/all/indicator/{IT.NET.BNDW|IT.NET.BNDW.PC}?format=json&per_page=20000&date=2015:2026`, UA, timeout 45 s, body ≤16 MiB, 3 próby z backoffem/`Retry-After`, atomowy błąd, klucze `worldbank:indicator:IT.NET.BNDW`/`.PC`, jedno `reserve_run_budget`/run, `RequestCap` 6, seed `daily_budget=24`, `refresh_interval_secs=3600`. Fallback offline CSV/JSON przez `network-bandwidth-import`. |
| `MLAB_NDT` | `approved+enabled`, `consent_required=false` | **CC0 1.0 Universal**; atrybucja `The M-Lab NDT (Network Diagnostic Tool) Dataset, https://measurementlab.net/data/ndt/`; `https://www.measurementlab.net/data/ndt/` | Wyłącznie offline CLI `network-performance-import` z zagregowanych CSV/JSON (BigQuery `measurement-lab.ndt.unified_downloads`/`unified_uploads`). Wymagana subskrypcja grupy **M-Lab Discuss** i projektu `measurement-lab`; eksport z konta użytkownika poza aplikacją — **bez SDK/sekretów w runtime/repo**. Brak IP/UUID/raw. |
| `OOKLA_OPEN` | `approved+enabled`, `consent_required=false` | **CC BY-NC-SA 4.0**; atrybucja `Speedtest by Ookla Global Fixed and Mobile Network Performance Map Tiles (CC BY-NC-SA 4.0)`; `https://github.com/teamookla/ookla-open-data` | Tylko niekomercyjnie/badawczo, z atrybucją i **share-alike** dla bazy pochodnej. Offline CLI z zagregowanych CSV/JSON; S3 `s3://ookla-open-data --no-sign-request` (kwartalnie Q1 2019–Q1 2026), agregacja kafelków offline DuckDB/ogr2ogr (minimum 100 testów). Bez geometrii kafelków/quadkey/GPS/IP/UUID/raw; brak pobierania świata w aplikacji. |
| przywrócone źródła | `pending+disabled` / `approved+disabled`, bez danych | Patrz [`network-source-outreach.md`](network-source-outreach.md) (m.in. `RPKI_RIPE`, `CAIDA_*`, `TELEGEOGRAPHY`, benchmarki, `IT_AGCOM_COVERAGE`, `OPENCELLID` jako istniejący kontekst komórkowy) | Brak danych/workerów/importów w W7; `OPENCELLID` pozostaje istniejącym `approved+enabled` opcjonalnym kontekstem (CC BY-SA 4.0, nie mieszać z UKE/pokryciem/przepustowością). |

`MLAB_NDT`/`OOKLA_OPEN` nie mają workerów HTTP ani aplikacji Coolify (CLI
offline, bez sekretów). `WORLD_BANK_BANDWIDTH` ma worker `worldbank-bandwidth`
z rolą `rf_network_worker` (`DATABASE_URL`), bez sekretów. API v2 World Bank może zwracać 502/WAF
— wtedy użyj udokumentowanego fallbacku offline; nie zwiększaj limitów ani
nie omijaj WAF.

## Worker `worldbank-bandwidth`

```bash
WORKER_SOURCE=worldbank-bandwidth DATABASE_URL="$RF_NETWORK_WORKER_DATABASE_URL" \
  worker-runtime run --once
```

- Bramka `WORLD_BANK_BANDWIDTH` (approved+enabled+consent) przed budżetem i
  HTTP. Jedno `reserve_run_budget` na run (`daily_budget=24`) i
  `RequestCap::new(6)` (2 wskaźniki × max 3 próby). Klucze cache per
  wskaźnik; conditional GET/304 z walidatorami; 200 → parse i upsert +
  odroczony `record_success`; 304/200 z tym samym hashem → skip
  parse/upsert/soft-delete, `record_not_modified`; mieszany 304/200 zachowuje
  niezmieniony wskaźnik; 304 bez wcześniejszych danych lub brak jednego
  wskaźnika → błąd/`record_error`, zero zapisów i zero soft-delete; błąd
  transport/HTTP/parse → zredagowany URL-free `record_error` i atomowy
  rollback. Retry 429/5xx z `Retry-After`, `cache_backoff_active` przed HTTP.
- Parser przyjmuje wyłącznie `IT.NET.BNDW` (jednostka `Mbps`) i
  `IT.NET.BNDW.PC` (`bps_per_user`), rok 2000–2100, wartość skończoną ≥0,
  pomija puste/null; normalizuje jednostkę wg wskaźnika (ignoruje `unit` z
  API). Tylko kraje `geo_countries.in_scope` po `iso3`. Wymagane **oba**
  wskaźniki; zapis w jednej transakcji do `network_country_bandwidth`
  (klucz `source_key,country_code,year,indicator`), wspólny watermark
  `fetched_at`, soft-delete tylko `WORLD_BANK_BANDWIDTH` starszych wierszy,
  audyt `network_import_runs(import_kind='PERFORMANCE',
  dataset_name='worldbank-it-net-bndw', dataset_version='2015:2026',
  record_counts={IT.NET.BNDW,IT.NET.BNDW.PC})`. Brak zmian w innych
  tabelach, brak `raw`/PII. `file_sha256` = SHA-256 ciał 200 w kolejności
  `INDICATORS` (lub brak dla samego 304? dla runu z 200 liczony z ciał; przy
  samych 304 bez zapisu audytu).

## Offline CLI `network-bandwidth-import`

```text
network-bandwidth-import --source WORLD_BANK_BANDWIDTH \
  --format csv|json --file <PATH> [--dry-run]
```

- CSV nagłówek dokładnie `country_iso3,year,indicator,value` (brak/extra/
  duplikat kolumny odrzuca plik); JSON `{"rows":[{"country_iso3":"POL",
  "year":2024,"indicator":"IT.NET.BNDW","value":1234.5}, ...]}` lub tablica
  wierszy (nieznane pola ignorowane). `country_iso3` = 3 wielkie litery
  mapowane na `geo_countries.iso3` w scope; `year` 2000–2100; `indicator` z
  allowlisty; `value` skończone ≥0. **Oba wskaźniki muszą być obecne** w
  pliku; jednostka wyliczana z wskaźnika. `--dry-run` parsuje/waliduje i
  (gdy `DATABASE_URL` ustawione) mapuje unikalne wiersze w scope bez zapisu;
  bez bazy zwraca liczbę sparsowanych wierszy. Poza dry-run wymaga
  `DATABASE_URL` i bramki approved+enabled; błąd gate → `source gate blocked:
  WORLD_BANK_BANDWIDTH`; zapis/soft-delete/audyt jak worker, bez HTTP/cache
  (offline CLI w allowliście polityki cache).

```bash
# Fallback przy 502/WAF World Bank (najpierw walidacja)
DATABASE_URL="$OWNER_DATABASE_URL" network-bandwidth-import \
  --source WORLD_BANK_BANDWIDTH --format csv \
  --file worldbank_offline.csv --dry-run
# Następnie bez --dry-run (owner/CLI, approved+enabled)
```

## Offline CLI `network-performance-import`

```text
network-performance-import --source MLAB_NDT|OOKLA_OPEN \
  --format csv|json --file <PATH> --dataset-name <NAME> \
  [--dataset-version <V>] [--dry-run]
```

- **CSV** ma dokładnie 12 kolumn:
  `country_code,city_ref,city_name,operator_asn,operator_name,network_kind,
  period_start,period_end,sample_count,median_download_mbps,
  median_upload_mbps,median_latency_ms`. JSON `{"rows":[...]}` lub tablica
  wierszy (nieznane pola ignorowane).
- Walidacja: `country_code` wspierany i w `geo_countries.in_scope`;
  `network_kind` ∈ `FIXED|MOBILE|ALL` z regułą per źródło:
  **`MLAB_NDT` tylko `ALL`**, **`OOKLA_OPEN` tylko `FIXED|MOBILE`**
  (inaczej `invalid_network_kind_for_source`); daty `YYYY-MM-DD`, lata
  2000–2100, `period_start <= period_end`; **`sample_count >= 100`**
  (`sample_count_below_min`); co najmniej jedna metryka mediany skończona
  ≥0 (NULL dozwolone dla brakujących); `operator_name` ≤200 znaków, bez `@`/
  control (puste → NULL); `operator_key` ≤200.
- Rozwiązywanie: `city_ref` przez aktywne `network_cities.city_key` lub
  aktywne `network_city_external_refs(ref_type='CITY')`; w przeciwnym razie
  fallback po kraju + `normalized_name = rf_unaccent(lower(city_name))`
  dokładnie jedno miasto; brak/niejednoznaczność → `city_id=NULL` z
  zachowanym `city_name` (bez fabrykowania miasta). `operator_asn` →
  aktywne unikalne `network_operators.asn` (inaczej `operator_id=NULL`);
  `operator_key` = `asn:<n>`, `name:<rf_unaccent(lower(name))>` lub `''`.
  Duplikaty rozwiązanych kluczy → `skipped` (pierwszy wygrywa).
- Bramka: `MLAB_NDT`/`OOKLA_OPEN` approved+enabled+consent; dry-run
  parsuje/raportuje bez zapisu (dozwolony dla istniejących pending/disabled);
  poza dry-run błąd gate `source gate blocked: <KEY>`, brak zaakceptowanych
  wierszy = rollback bez zapisu. Zapis w jednej transakcji do
  `network_performance_samples` (unique `NULLS NOT DISTINCT`), soft-delete
  tylko własnego źródła starszych `fetched_at`, audyt
  `network_import_runs(import_kind='PERFORMANCE', dataset_name/version,
  file_sha256=sha256(bytes), record_counts={accepted,rejected,skipped})`.
  Brak zmian w `network_sites`/`stations`/`network_routes`/miastach/
  operatorach; brak IP/UUID/geometrii kafelków/raw/PII.

### Przygotowanie agregatów offline (tylko dokumentacja, poza CI)

M-Lab (BigQuery; wymagane konto z subskrypcją M-Lab Discuss i projektem
`measurement-lab`; nie używaj SDK w aplikacji):

```sql
-- Przykład ilustracyjny: agregacja kraj/miasto/operator/okres, >=100 próbek.
-- Kolumny city_ref/operator_asn dopasuj do allowlistowanych mapowań;
-- nie eksportuj IP, UUID, surowych wierszy ani danych osobowych.
SELECT client.Geo.CountryCode AS country_code,
       client.Geo.City AS city_name,
       client.Network.ASNumber AS operator_asn,
       'ALL' AS network_kind,
       DATE_TRUNC(DATE(a.TestTime), MONTH) AS period_start,
       LAST_DAY(DATE_TRUNC(DATE(a.TestTime), MONTH)) AS period_end,
       COUNT(*) AS sample_count,
       APPROX_QUANTILES(a.MeanThroughputMbps, 2)[OFFSET(1)] AS median_download_mbps,
       APPROX_QUANTILES(a.MinRTT, 2)[OFFSET(1)] AS median_latency_ms
FROM `measurement-lab.ndt.unified_downloads` AS a
WHERE DATE(a.TestTime) >= DATE_SUB(CURRENT_DATE(), INTERVAL 90 DAY)
GROUP BY 1,2,3,4,5,6
HAVING COUNT(*) >= 100
```

Ookla (S3 `s3://ookla-open-data --no-sign-request`, kwartalnie, Q1 2019–Q1
2026; agregacja kafelków offline DuckDB/ogr2ogr; mapowanie centroidu kafelka
do miasta lub tylko kraju — nigdy nie zapisuj geometrii kafelka/quadkey):

```bash
# Przykład ilustracyjny offline (DuckDB) — nie uruchamiaj w CI.
# 1) pobierz wybrany kwartał z s3://ookla-open-data --no-sign-request
# 2) połącz kafelki z krajem/miastem (centroid tile -> city/country),
#    zlicz testy (sample_count), licz mediany avg_d_kbps/avg_u_kbps/avg_lat_ms,
#    odfiltruj sample_count < 100, network_kind FIXED/MOBILE.
# 3) wyeksportuj CSV/JSON zgodny z 12 kolumnami powyżej.
```

Przykłady importu:

```bash
DATABASE_URL="$OWNER_DATABASE_URL" network-performance-import \
  --source MLAB_NDT --format csv --file mlab.csv \
  --dataset-name mlab-ndt --dry-run

DATABASE_URL="$OWNER_DATABASE_URL" network-performance-import \
  --source OOKLA_OPEN --format json --file ookla.json \
  --dataset-name ookla-open-q1-2026 --dataset-version 2026-Q1
```

## API, MVT i UI

`GET /api/v1/analytics/network/bandwidth?country=&city_id=&source=&network_kind=&year=&limit=`
— sesja wymagana (401), current-only (`as_of` → 400
`as_of is not supported for current data`), `Cache-Control: no-store`, błędy
`{error:{code,message}}`. Walidacja: `country` ISO2, `city_id` >0,
`year` 2000–2100, `network_kind` `FIXED|MOBILE|ALL`, `source` z allowlisty
`PEERINGDB|WORLD_BANK_BANDWIDTH|MLAB_NDT|OOKLA_OPEN` (uppercase), `limit`
1–200 (domyślnie 50, stosowane tylko do `measured`).

Odpowiedź `NetworkBandwidthAnalyticsResponse`:
`generated_at, gated, declared_ixp_available, country_bandwidth_available,
measured_available, declared_ixp, country_bandwidth, measured, by_source,
freshness`. Trzy niezależne sekcje (nigdy nie sumowane/mieszane):

- **Deklarowana IXP** (`PEERINGDB`): aktywne gated `network_ixp_members` +
  aktywne gated `network_ixps`; sumy `declared_speed_mbps`/
  `operational_speed_mbps`/portów, `ixp_count`, `top_ixps` (max 20, sort
  `declared_speed_mbps DESC, ixp_id ASC`), nazwa miasta gated; `declared_*`
  i `operational_*`, nigdy tekst noty w API (nota w UI/popupach/legendach).
- **Krajowa** (`WORLD_BANK_BANDWIDTH`): aktywne gated
  `network_country_bandwidth`; bez `year` wybiera najnowszy rok per
  kraj+wskaźnik, max 100, sort `country_code, indicator`; `indicator`,
  `year`, `value`, `unit` (`Mbps`/`bps_per_user`), źródło i polska nazwa
  kraju.
- **Zmierzona** (`MLAB_NDT`/`OOKLA_OPEN`): aktywne gated
  `network_performance_samples` z `sample_count >= 100`; `limit` domyślnie
  50 (max 200), sort `period_end DESC, source_key, country_code, city_id NULLS
  LAST, operator_key`; `country_code,city_id,city_name,operator_id,
  operator_name,network_kind,period_start,period_end,sample_count,
  median_download_mbps,median_upload_mbps,median_latency_ms,source_key`;
  NULL-e metryk zachowane.

`*_available` odzwierciedla approved+enabled źródła (nawet z zerem wierszy);
`source` filter zawęża tylko swoją sekcję (pozostałe `*_available=false` i
puste) oraz `by_source`/`freshness`; `gated=true` gdy wszystkie trzy sekcje
niedostępne. `by_source` i `freshness` mają kanoniczne 4 źródła w kolejności
`PEERINGDB, WORLD_BANK_BANDWIDTH, MLAB_NDT, OOKLA_OPEN` (licencje/atrybucje,
bez sekretów). Kuration admina (suppress/merge/approx) jest stosowana do
IXP/miast/operatorów.

**MVT `network_performance`**:
`GET /api/v1/map/tiles/network_performance/{z}/{x}/{y}.mvt` — current-only,
minzoom 4, limit 2000, punkt miasta, source-gated; osobne CTE declared/
measured (bez cross-product): properties `city_id,name,country_code,
declared_ixp_speed_mbps,declared_ixp_port_count,measured_median_download_mbps,
measured_median_upload_mbps,measured_median_latency_ms,measured_sample_count,
measured_period_end,source_keys` (posortowany string rozdzielony przecinkami;
declared provenance = źródła IXP + members). Wartości measured z najnowszego
`period_end` są łączone średnią ważoną liczbą próbek (pojedynczy wiersz = jego
mediana); brak sekcji = NULL. W stylu mapy **dwie osobne warstwy**
`networkPerformanceDeclared` (fiolet, skala Gb/s) i
`networkPerformanceMeasured` (błękit, skala Mbps) — nigdy jedna wspólna
skala. `as_of`/`category`/`source` → 400. Warstwa `network-performance`
(„Wydajność i pojemność IXP”) domyślnie wyłączona; legenda/popup rozdzielają
noty `DECLARED_IXP_METRIC_NOTE` i `MEASURED_PERF_METRIC_NOTE`, okres,
jednostki, `Brak danych ≠ brak zjawiska`.

UI `/network?tab=bandwidth` („Przepustowość”): URL-owned `source`
(`bwSource`), `year`, `network_kind` (API `network_kind`), `country`,
`city_id` (`measuredCity`). Trzy wizualnie rozdzielone bloki z własnymi
nagłówkami i notami: deklarowana pojemność IXP (PeeringDB), przepustowość
krajowa (ITU/World Bank), wydajność zmierzona (M-Lab/Ookla) — z KPI/tabelami,
okresem, jednostką, źródłem, próbkami i medianami; `source` zawęża sekcję
(pozostałe pokazują `Brak danych dla wybranych filtrów lub źródła`);
`*_available=false` per sekcja; `gated` pełny empty state; brak `raw`/IP/
UUID; brak mieszania/sumowania metryk. Atrybucja: `Deklarowana pojemność
IXP: PeeringDB (AUP, self-reported) · Międzynarodowa przepustowość: ITU via
World Bank Open Data (CC BY 4.0) · Zmierzona przepustowość: The M-Lab NDT
Dataset (CC0 1.0), Speedtest by Ookla (CC BY-NC-SA 4.0)`. Eksporty admina i
mapa PNG: [`network-admin.md`](network-admin.md).

## Testy i troubleshooting

```bash
(cd backend && sqlx migrate run)
./scripts/bootstrap-db-roles.sh && ./scripts/check-db-roles.sh
./scripts/check-source-catalog.sh

(cd backend && cargo test -p worker-runtime --test worldbank_bandwidth --test network_performance_import)
(cd backend && cargo test -p worker-runtime --bin network-bandwidth-import --bin network-performance-import)
set -a; . ./.env; set +a
(cd backend && cargo test -p worker-runtime --test worldbank_bandwidth --test network_performance_import -- --ignored --test-threads=1)
(cd backend && cargo test -p api-server --test network_bandwidth_api --test network_bandwidth_gate --test network_enrichment_tiles -- --ignored)
./scripts/tests/check-worker-cache-policy.sh
```

- **503/502/WAF World Bank** — poczekaj na backoff; po powtórnym błędzie
  użyj offline `network-bandwidth-import` z CSV/JSON (oba wskaźniki, nagłówek
  `country_iso3,year,indicator,value`), najpierw `--dry-run`. Nie omijaj WAF
  ani nie zwiększaj budżetu bez aktualizacji katalogu.
- **`sample_count_below_min`** — zwiększ agregację; minimum to 100 próbek
  (nie zapisuj mniejszych próbek).
- **`invalid_network_kind_for_source`** — `MLAB_NDT` wymaga `ALL`,
  `OOKLA_OPEN` `FIXED`/`MOBILE`; nie mieszaj metodologii.
- **`source gate blocked: <KEY>`** — sprawdź `source_catalog`; źródła
  pending/disabled nie zapisują danych. `--dry-run` nie zapisuje.
- **Brak danych w sekcji mimo wierszy** — źródło wyłączone/pending, brak
  `sample_count>=100`, albo `source` filter zawęża inne sekcje. Sprawdź
  `/network` → Źródła i `source_freshness`.
- **`as_of` 400** — endpoint jest current-only. Historia przepustowości:
  [`network-history.md`](network-history.md).
- Wszystkie fixture/testy są syntetyczne (syntetyczne operator/miasta/
  prefiksy; brak prawdziwych rekordów M-Lab/Ookla/World Bank, sekretów,
  IP/UUID/quadkey).
