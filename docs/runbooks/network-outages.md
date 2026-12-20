# Awarie, jakość i ruch IXP — Cloudflare Radar, OONI, PCH i źródła warunkowe

Ten runbook opisuje warstwę awarii/ruchu/jakości Wave 7: worker
`cloudflare-radar`, offline CLI `network-ooni-import` i
`network-ixp-traffic-import`, tabele `network_outage_events`,
`network_network_metrics` i `network_ixp_traffic_samples`, endpointy
`/api/infra/v1/network/outages`, `/api/v1/analytics/network/outages`,
`/api/v1/analytics/network/ixp-traffic`, MVT `network_outage_events` oraz
statusy źródeł warunkowych. Polityka HTTP/cache/budżetów:
[`worker-http-cache.md`](worker-http-cache.md). Macierz źródeł:
[`network-source-outreach.md`](network-source-outreach.md).

## Zakres i ostrzeżenia semantyczne

- **Cloudflare Radar** (`CLOUDFLARE_RADAR`, `approved+enabled`, CC BY-NC 4.0,
  użycie wyłącznie niekomercyjne/badawcze) to **próbka sieci Cloudflare**, a
  nie pełny obraz Internetu: **brak zdarzenia nie oznacza braku awarii**.
- **OONI** (`OONI`, `approved+enabled`, CC BY-NC-SA 4.0, tylko
  niekomercyjnie, atrybucja i share-alike) to wyłącznie zagregowany
  `ANOMALY_INDEX` na poziomie kraj/ASN (0–100%, ≥100 próbek) — **nie
  potwierdzona awaria**. Surowych pomiarów, `probe_id`/`measurement_id`, IP,
  URL-i, `input` i `raw` nie wolno importować ani przechowywać.
- **PCH IXP Directory** (`PCH_IXP_DIRECTORY`, `approved+enabled`, CC BY-NC-SA
  3.0 Unported dla danych API / 4.0 dla strony; niekomercyjnie z atrybucją i
  share-alike) daje katalog IXP i publiczne statystyki wyłącznie offline po
  weryfikacji jednostki i okresu. Surowe pola `traf/avg/trgh` opisane jako
  „bytes” **nie są mapowane bez potwierdzonej konwersji**; przyjmowany jest
  tylko jawny `unit=Gbps` i `sample_kind=PUBLIC_STATS`. Nie mieszać z
  deklarowaną pojemnością portów PeeringDB (`network_ixp_members`).
- **IODA** (`pending+disabled`, `consent_required=true`) — brak formalnej
  licencji, copyright Georgia Tech Research Corporation; wymagana pisemna
  zgoda (`consent_reference`/`consent_date`).
- **IXP_TRAFFIC_OPTIONAL** (`pending+disabled`, `consent_required=true`) —
  customer-scoped/IX-API, umowa/pisemna zgoda per IXP; brak publicznego
  otwartego API statystyk.
- **ISOC_PULSE** (`pending+disabled`, `consent_required=false`) — token/T&C
  (`ISOC_PULSE_TOKEN`, tylko env), wyłącznie niekomercyjne zagregowane
  wskaźniki kraj/ASN, bez redystrybucji/raw; brak danych w repo.
- Wszystkie endpointy są chronione sesją, **current-only** (`as_of` → 400
  `as_of is not supported for current data`), source-gated, `no-store`.
  Źródła `pending`/`disabled` nie zwracają danych. Zero scrapingu i zero
  rzeczywistych danych w repo/testach/DB. Nie modyfikuje `network_sites`,
  `stations`, `external_sites`, tras ani pokrycia.

## Cloudflare Radar — worker `cloudflare-radar`

```bash
WORKER_SOURCE=cloudflare-radar DATABASE_URL="$OWNER_DATABASE_URL" \
  CLOUDFLARE_RADAR_API_TOKEN="<sekret z Coolify>" \
  worker-runtime run --once
```

- Endpointy (baza `https://api.cloudflare.com/client/v4/radar`, nagłówek
  `Authorization: Bearer $CLOUDFLARE_RADAR_API_TOKEN`, User-Agent
  `rf-platform-radar/0.1`, timeout 30 s, limit body 4 MiB):
  - `GET /annotations/outages?format=json&dateRange=7d&limit=100`
  - `GET /quality/iqi/summary?format=json&dateRange=7d`
  - `GET /http/timeseries?format=json&dateRange=7d&aggInterval=1d`
- **Token wyłącznie env/Coolify** (`CLOUDFLARE_RADAR_API_TOKEN` w
  `source_catalog.api_key_env`); nigdy w repo, DB, `fetch_cache`, logach,
  błędach ani obrazie. Brak/pusty token → worker loguje tylko nazwę źródła,
  zwraca `Ok(RunStats::default())` i wykonuje **zero HTTP**, zero zapisów
  cache/budżetu/domeny. Bramka `CLOUDFLARE_RADAR` (approved+enabled+consent)
  działa przed budżetem i HTTP.
- Cache/budżet: klucze per endpoint `cloudflare_radar:outages`,
  `cloudflare_radar:quality_iqi`, `cloudflare_radar:http_timeseries`;
  conditional GET/304 z walidatorami (token nie jest zapisywany w
  `fetch_cache`); 200 → parse + transakcyjny upsert + odroczony
  `record_success` (etag/last_modified/hash, nigdy body); 304 lub 200 z
  identycznym hashem → skip parse/upsert/soft-delete, `record_not_modified`;
  mieszany 304/200 zachowuje wiersze niezmienionych endpointów; 304 bez
  wcześniejszych danych → `record_error` + błąd; błąd transport/HTTP/parse/
  zapisu → zredagowany URL-free `record_error` per endpoint i atomowy
  rollback (bez częściowych zapisów/soft-delete). Jedno `reserve_run_budget`
  na run (seed `daily_budget=12`), `RequestCap::new(9)` na 3 endpointy × 3
  próby, retry 429/5xx z `Retry-After`, `cache_backoff_active` przed HTTP.
- Parser allowlist: outage `id,title,description,scope,country,asn,city_code,
  ixp_code,severity,timestamps,source_url` (HTML/script/style usuwane,
  encje dekodowane, whitespace zwijany, max 300 znaków, `@`/niebezpieczne
  URL-e odrzucane); metryki per endpoint: quality `QUALITY_INDEX`,
  `LATENCY_MS`, `JITTER_MS`, `PACKET_LOSS_PCT`, `ANOMALY_INDEX`; timeseries
  `TRAFFIC_INDEX`, `OUTAGE_SIGNAL`; wartości skończone ≥0, `period_end >
  period_start`, jednostka z allowlisty. Tylko kraje `geo_countries.in_scope`;
  aliasy odpowiedzi: `result` może być tablicą lub obiektem — dla outages
  tablica jest pod `annotations`/`outages`/`events`, a dla metryk pod
  `summary`/`rows`/`series`/`metrics`/`data`; parser akceptuje też aliasy pól
  (`id`/`external_id`/`outage_id`, `country_code`/`countryCode`/`country` lub
  pojedyncze `locations`, `entity_code`/`country_code`/`country`/`entity`,
  `asn`/`entity`, `period_start`/`periodStart`/`start`,
  `period_end`/`periodEnd`/`end`, `started_at`/`startDate`/`start_time`,
  `ended_at`/`endDate`/`end_time`,
  `detected_at`/`detectedDate`/`detected_time`/`created_at`/`createdAt`,
  `city_code`/`cityCode`/`city`, `ixp_code`/`ixpCode`/`ixp`,
  `source_url`/`url`/`link`, `title`/`description`/`name`). Do zapisu trafiają
  wyłącznie kanoniczne kolumny allowlisty, bez raw i pól spoza reguł; tylko kraje `geo_countries.in_scope`;
  `city_id`/`ixp_id` wyłącznie po dokładnym rozpoznaniu kodu (inaczej NULL,
  bez geokodowania); ASN kraju rozwiązywany ze źródła lub aktywnego gated
  `network_asns`/`network_operators`.
- Zapis: `network_outage_events` / `network_network_metrics`, soft-delete
  tylko `CLOUDFLARE_RADAR` starszych wierszy, audyt
  `network_import_runs(import_kind='METRICS', dataset_name='cloudflare-radar-7d',
  record_counts={outage_events,metric_points})`; brak `raw`/IP/PII.
- Worker app w Coolify (`rf-cloudflare-radar-worker`) może istnieć dopiero po
  migracji `0063`; bramka zamknięta lub brak tokena kończą się bezpiecznie
  (zero HTTP, zero zapisów). Nie dodawaj tokena do CI/repo. Szczegóły
  wdrożenia: [`deploy/coolify.md`](../../deploy/coolify.md).

## OONI — offline CLI `network-ooni-import`

Najpierw przygotuj **zagregowane** wskaźniki kraj/ASN offline z oficjalnego
S3 `s3://ooni-data-eu-fra` (`--no-sign-request`) lub API OONI; nie pobieraj
tych danych w aplikacji ani w CI. Przykład rozpoznania:

```bash
aws s3 ls s3://ooni-data-eu-fra --no-sign-request
# Agregację do ANOMALY_INDEX (0–100%, ≥100 próbek) wykonaj skryptem offline
# poza repo; nie zapisuj surowych pomiarów, IP, URL-i ani ID probe/measurement.
```

Kanoniczny kontrakt (CSV nagłówek lub JSON `{"rows":[...]}` / tablica):

```text
network-ooni-import --source OONI --format csv|json --file <PATH> \
  --dataset-name <NAME> [--dataset-version <V>] [--dry-run]
```

- CSV ma dokładnie 8 kolumn:
  `scope,entity_code,metric,period_start,period_end,value,unit,sample_count`.
  `scope` ∈ `COUNTRY|ASN`; `entity_code` = ISO2 wspieranego kraju Europy lub
  ASN 1..4294967295; `metric='ANOMALY_INDEX'`; `unit='percent'`; `value` 0..100;
  `period_start`/`period_end` RFC3339 lub data z `period_end > period_start`;
  `sample_count >= 100`.
- Pliki z polami `probe_id`, `measurement_id`, `ip`, `url`, `test_url`,
  `raw`, `input`, `ip_address`, `probe_*`, `raw_*`, `*email*`, `*phone*`,
  `*contact*` są odrzucane (`forbidden_field`); nieznane/duplikaty/brak
  kolumn odrzucają plik, a wartości nie są echo-wane w błędach.
- Bramka `OONI` approved+enabled; dry-run waliduje (DB-free lub z bazą) bez
  zapisów; poza dry-run transakcja zapisuje `network_network_metrics`
  (`source_key='OONI'`, `scope`, `entity_code`, `metric='ANOMALY_INDEX'`,
  `unit='percent'`, okres, wartość, próbki), soft-delete tylko własnego
  źródła i audyt `METRICS` z sha256 pliku. Duplikaty w pliku są pomijane.
  Unrelated tabele pozostają nietknięte.

## PCH IXP Directory i IXP traffic — offline CLI `network-ixp-traffic-import`

```text
network-ixp-traffic-import \
  --source PCH_IXP_DIRECTORY|IXP_TRAFFIC_OPTIONAL|TEST_* \
  --format csv|json|directory-csv|directory-json \
  --file <PATH> --dataset-name <NAME> [--dataset-version <V>] [--dry-run]
```

Tryb katalogowy (`directory-csv`/`directory-json`) jest dozwolony wyłącznie
dla `PCH_IXP_DIRECTORY`; pojedyncze źródło katalogu z oficjalnego eksportu
`https://pch.net/api/ixp/directory/Active?format=csv` (bez scrapingu HTML).
Bezpieczne kolumny wejściowe: `id,ctry,cit,name,stat,date,prts,lat,lon,updt`
(wymagane `id`,`name`,`ctry`); `date` i `updt` są wyłącznie akceptowane jako
bezpieczne kolumny nagłówka/allowlisty i nie są walidowane ani zapisywane
(parsed-only/ignored), a `stat`,`prts`,`lat`,`lon` mapują się na status,
licznik portów i opcjonalną lokalizację. Kolumny `URL`/`rank`/kontakty/`raw`
i inne nieznane są ignorowane i nigdy nie zapisywane/echo-wane. Publiczne
współrzędne trafiają do `location` tylko gdy obie są poprawne; w przeciwnym
razie `location=NULL` z `CITY`/`UNKNOWN` (bez fabrykowania). Kraje spoza
`geo_countries.in_scope` są pomijane; miasto rozwiązywane po nazwie+kraju
(inaczej NULL). Zapis do `network_ixps` (`source_key='PCH_IXP_DIRECTORY'`,
`external_id=id`), soft-delete tylko własnego źródła, audyt `FACILITIES`.

Tryb statystyk (`csv`/`json`) przyjmuje wiersze:

- wymagane: `ixp_external_id`, `metric` (`TRAFFIC_GBPS_AVG`,
  `TRAFFIC_GBPS_PEAK`, `TRAFFIC_GBPS_95TH`), `period_start`, `period_end`
  (data, 2000–2100, `end >= start`), `value` ≥0, `sample_kind`
  (`PUBLIC_STATS|CUSTOMER_SCOPED`);
- opcjonalne: `ixp_name`, `unit`. Dla `PCH_IXP_DIRECTORY` wymagane jest
  jawne `unit=Gbps` i `sample_kind=PUBLIC_STATS`; inne jednostki → błąd
  `invalid_unit`/`unverified_unit`. Surowe kolumny `traf`/`avg`/`trgh`,
  `raw`, `ip`, `email`, `phone`, `contact*`, `client*` odrzucają plik
  (`forbidden_field`).
- `IXP_TRAFFIC_OPTIONAL` (oraz źródła `TEST_*` w testach) wymagają
  approved+enabled i kompletnego `consent_reference`/`consent_date`; inaczej
  `source gate blocked: <KEY>`. `PCH_IXP_DIRECTORY` jest approved+enabled.
  `--dry-run` waliduje istniejące źródła (także pending/disabled) bez zapisów.
- Rozwiązywanie IXP: aktywne unikalne `network_ixps.external_id`, w
  przeciwnym razie unikalna znormalizowana nazwa; przy niejednoznaczności
  `ixp_id=NULL` przy zachowaniu wymaganego `ixp_external_id`. Zapis do
  `network_ixp_traffic_samples`, soft-delete własnego źródła, audyt `METRICS`.
  PCH nigdy nie jest mieszany z deklarowaną pojemnością PeeringDB.

## API i analityka

| Metoda | Ścieżka | Zakres i parametry |
| --- | --- | --- |
| `GET` | `/api/infra/v1/network/outages` | `Page<NetworkOutageEventSummary>` (`items,total,limit,offset`); `id,source_key,external_id,title,scope,country_code,asn,city_id,city_name,ixp_id,severity,started_at,ended_at,detected_at,source_url`. Filtry: `country` (ISO2), `asn` (1..4294967295), `scope` (`COUNTRY|ASN`), `from`/`to` (data lub RFC3339; domyślnie ostatnie 30 dni; max 366 dni, `to` data = 23:59:59.999999 UTC), `limit` 1–200 (domyślnie 50, poza zakresem 400), `offset`. Tylko `CLOUDFLARE_RADAR`/`IODA` gdy approved+enabled+zgoda (IODA wymaga zgody nawet gdyby flaga nie była ustawiona). Sort `detected_at DESC, id DESC`. `source_url` tylko z DB, nigdy fabrykowany. |
| `GET` | `/api/v1/analytics/network/outages` | `country`, `from`, `to`. Odpowiedź: `generated_at,gated,outages_available,metrics_available,ixp_traffic_available,notices,totals{outages,countries,asns,metric_points},by_country,by_metric,outages(max 50),ixp_samples(max 50),by_source,freshness`. `by_country`: `country_code,country_name_pl,outages,asns,metric_points`; `by_metric`: `metric,unit,points,latest_value,latest_period_end` (max 20 grup). `by_source`/`freshness` mają kanoniczne 6 źródeł: `CLOUDFLARE_RADAR,OONI,PCH_IXP_DIRECTORY,IODA,IXP_TRAFFIC_OPTIONAL,ISOC_PULSE`. `notices` w kolejności: Cloudflare sample, OONI anomaly, PCH unit + warunkowy `IXP_TRAFFIC_PENDING_NOTICE` dopóki `IXP_TRAFFIC_OPTIONAL` nie jest aktywne+zgodne. |
| `GET` | `/api/v1/analytics/network/ixp-traffic` | `ixp_id` (>0), `from`, `to`, `limit` 1–200 (domyślnie 50). Odpowiedź: `generated_at,available,gated,notice,samples[{source_key,ixp_id,ixp_external_id,ixp_name,metric,period_start,period_end,value,unit:'Gbps',sample_kind}]`. Tylko `PCH_IXP_DIRECTORY` (`PUBLIC_STATS`, `unit=Gbps`) lub źródła approved+enabled z kompletnym pisemnym dowodem zgody; `IXP_TRAFFIC_OPTIONAL` pending/disabled ukryte. `available=false`/`gated=true`/puste próbki gdy brak dopuszczalnego źródła. |

Wspólne: 401 bez sesji, 403 CSRF tylko dla mutacji (tu brak mutacji),
`as_of` → 400, `Cache-Control: no-store`, błędy `{error:{code,message}}`.
Dokładne noty (backend/UI):

- `Dane Cloudflare Radar pochodzą z próbki sieci Cloudflare — nie są pełnym obrazem Internetu; brak zdarzenia nie oznacza braku awarii.`
- `Dane OONI to zagregowane wskaźniki anomalii — nie potwierdzona awaria; CC BY-NC-SA 4.0, tylko niekomercyjnie.`
- `PCH IXP Directory: publiczne statystyki tylko po weryfikacji jednostki/okresu; brak danych = brak wartości.`
- `Statystyki IXP_OPTIONAL: wymagana umowa i pisemna zgoda.`

**MVT `network_outage_events`**:
`GET /api/v1/map/tiles/network_outage_events/{z}/{x}/{y}.mvt` — current-only,
minzoom 3, limit 1000, source-gated, punkt tylko dla zdarzeń z rozpoznaną
lokalizacją miasta lub IXP (miasto → publiczna lokalizacja IXP → miasto IXP;
każdy krok gated/aktywny; brak lokalizacji = brak feature, bez sztucznego
geokodowania). Properties: `event_id,title` (HTML usunięty, max 300),
`scope,country_code,asn,severity,detected_at` (UTC ISO-8601),`source_key`.
`category`/`source`/`as_of` → 400. Warstwa `network-outage-events` („Awarie/ruch”)
jest domyślnie wyłączona, z legendą severity i notą próbki Cloudflare;
`Brak danych ≠ brak zjawiska`.

## UI `/network` — „Awarie i ruch”

Zakładka `?tab=outages` z URL-owned filtrami `outages_from`, `outages_to`
(`YYYY-MM-DD`, max 366 dni, `to` włączająco do końca dnia UTC),
`outages_country` (ISO2), `outages_asn`; mapowane na API `country`, `asn`,
`from`, `to` (limit 50 dla listy i IXP). Sekcje: KPI + flagi dostępności,
tabela zdarzeń (źródło, scope, kraj, ASN, severity, czas, opcjonalny
`source_url` przez `safeExternalUrl`), kraje, metryki z uczciwym znacznikiem
najnowszej wartości (bez wymyślonej serii historycznej), ruch IXP z notą PCH
i warunkowym ostrzeżeniem pending. Nie renderuje surowych enumów, IP, UUID,
probe/URL. Atrybucja:
`Cloudflare Radar (CC BY-NC 4.0, użycie niekomercyjne/badawcze); OONI (CC BY-NC-SA 4.0, agregaty kraj/ASN, tylko niekomercyjnie); PCH IXP Directory (CC BY-NC-SA 3.0 — dane API, katalog/publiczne statystyki po weryfikacji); IODA (Georgia Tech — tylko po pisemnej zgodzie); IXP_TRAFFIC_OPTIONAL — po umowie`.

## Testy i weryfikacja

```bash
(cd backend && sqlx migrate run)
./scripts/bootstrap-db-roles.sh && ./scripts/check-db-roles.sh
./scripts/check-source-catalog.sh

(cd backend && cargo test -p worker-runtime --test cloudflare_radar --test network_ooni_import --test network_ixp_traffic_import)
(cd backend && cargo test -p worker-runtime --bin worker-runtime cloudflare_radar)
(cd backend && cargo test -p worker-runtime --bin network-ooni-import --bin network-ixp-traffic-import)
set -a; . ./.env; set +a
(cd backend && cargo test -p worker-runtime --test cloudflare_radar --test network_ooni_import --test network_ixp_traffic_import -- --ignored --test-threads=1)
(cd backend && cargo test -p api-server --test network_outages_schema --test network_outages_api --test network_outages_gate -- --ignored)
(cd backend && cargo test -p api-server --test network_enrichment_tiles -- --ignored)
./scripts/tests/check-worker-cache-policy.sh
```

Fixture/testy są syntetyczne (brak prawdziwych incydentów, pomiarów OONI,
danych PCH, tokenów lub PII). Token Cloudflare tylko w env/Coolify. Źródła
`IODA`/`IXP_TRAFFIC_OPTIONAL`/`ISOC_PULSE` pozostają `pending+disabled` bez
danych i bez aplikacji Coolify; po przyszłym włączeniu wymagane są zgoda
(`consent_reference`/`consent_date` dla `consent_required=true`), wpis w PR,
syntetyczne fixture i testy bramki (patrz [`network-source-outreach.md`](network-source-outreach.md)).
