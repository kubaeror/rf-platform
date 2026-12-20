# Pokrycie krajowe — paczki FR/UK/AT/PT, import offline i UI „Pokrycie”

Ten runbook opisuje framework paczek pokrycia Wave 7: tabele
`network_coverage_units` i `network_coverage_stats`, offline CLI
`network-coverage-import`, endpointy `/api/infra/v1/network/coverage`,
`/coverage/packs`, `/api/v1/analytics/network/coverage`, MVT
`network_coverage` i zakładkę `/network?tab=coverage` (**Pokrycie**). Zakres:
tylko **agregaty** LAU/gmina/kraj/NUTS — bez adresów, postcode, współrzędnych
punktowych, komórek rastra, geometrii adresowej i danych osobowych. Brak
rzeczywistych danych w repo/testach/DB; wszystkie fixture są syntetyczne.
Macierz źródeł: [`network-source-outreach.md`](network-source-outreach.md).

## Źródła i statusy

| Źródło | Kraj / status | Licencja i atrybucja | Import / uwagi |
| --- | --- | --- | --- |
| `ARCEP_COVERAGE` | FR, `approved+enabled`, `consent_required=false` | **Licence Ouverte / Open Licence (Etalab)**; „ARCEP — Mon réseau mobile / données ouvertes”; `https://www.data.gouv.fr/datasets/mon-reseau-mobile` | Offline `network-coverage-import` z agregatów gminy/LAU (fixed/mobile/FWA). Tylko zagregowane wskaźniki; bez adresów/współrzędnych punktowych. |
| `OFCOM_CONNECTED_NATIONS` | GB (ISO2 `GB`, nie `UK`), `approved+enabled`, `consent_required=false` | **Open Government Licence v3.0**; `© Ofcom — Connected Nations (OGL v3.0)`; `https://www.ofcom.org.uk/about-ofcom/our-research/opendata` | Offline import wyłącznie plików LAU/national/nations; pliki postcode/output-area/address są odrzucane; bez adresów. |
| `RTR_BROADBAND_ATLAS` | AT, `approved+enabled`, `consent_required=false` | **CC BY 3.0 AT** (DCAT `data.gv.at`; **nie** CC BY 4.0 ani nieaktualne cc-by-sa); `Breitbandatlas — © RTR-GmbH / Breitbandbüro (CC BY 3.0 AT)`; `https://www.data.gv.at/breitbandatlas` | Offline agregacja rastra **100×100 m** do LAU/gminy poza repo, bez zapisu komórek rastra/adresów/postcode/punktów. |
| `ANACOM_COVERAGE` | PT, `approved+enabled`, `consent_required=false` | **CC BY 4.0** dla nowego zbioru GEO.ANACOM z **2026-12-07**; `ANACOM — Cobertura da Rede Fixa de Comunicações Eletrónicas (GEO.ANACOM, CC BY 4.0)`; `https://dados.gov.pt/datasets/cobertura-da-rede-fixa-de-comunicacoes-eletronicas` | WMS/Geo.ANACOM opisuje pokrycie potencjalne na poziomie adresu — import wyłącznie zagregowanych LAU/gmina przygotowanych offline; **stary wpis 2023 „Licença não especificada” nie jest używany**; bez adresów/postcode/geometrii adresowych. |
| `IT_AGCOM_COVERAGE` | IT, **`approved+disabled`** | CC BY 4.0; `BroadbandMap di Agcom — Autorità per le garanzie nelle comunicazioni (CC BY 4.0)`; `https://www.agcom.it/termini-e-condizioni`, pobrania `https://geo.agcom.it/opendata` | Gotowy backlog kolejnej paczki pokrycia **po importerze/fixture w PR**; brak realnych danych teraz; `enabled=false`. |
| `OPENCELLID` | istniejący `approved+enabled` (0039), `consent_required=false` | CC BY-SA 4.0; crowdsourced/estymowane lokalizacje, share-alike; `https://docs.opencellid.org/docs/attribution` | Opcjonalny kontekst komórkowy z notą jakościową; **nie regulator/5G**, nie mieszać z UKE/pokryciem; brak danych pokrycia w repo; nie jest pakietem pokrycia. |
| `EU_BROADBAND_COVERAGE`, `EU_DESI_DIGITAL_DECADE`, `EU_NATIONAL_COVERAGE` | UE/DE/ES/IE/NL/BE/PL/Nordics, **`pending+disabled`**, `consent_required=false` | Per-dataset/per-document/per-kraj licencja do weryfikacji/outreachu (`https://data.europa.eu/en`, `https://digital-decade-desi.digital-strategy.ec.europa.eu/`) | Weryfikacja licencji/outreach per dokument/kraj/portal przed przyszłym pakietem; bez scrapingu/danych w repo; cztery paczki FR/UK/AT/PT bez zmian. |

Tylko cztery zatwierdzone+włączone paczki (FR/GB/AT/PT) są dostępne w
endpointach i UI. `source` filter w API ma allowlistę wyłącznie tych czterech
kluczy (np. `IT_AGCOM_COVERAGE`/`EU_*` → 400). Brak workerów HTTP dla paczek
pokrycia — import jest offline CLI; nie ma aplikacji Coolify dla paczek.

## Format wejściowy

CLI:

```text
network-coverage-import --source ARCEP_COVERAGE|OFCOM_CONNECTED_NATIONS|RTR_BROADBAND_ATLAS|ANACOM_COVERAGE \
  --format csv|json --file <PATH> [--areas <GEOJSON>] \
  --dataset-name <NAME> [--dataset-version <V>] [--dry-run]
```

**CSV** — dokładnie 9 kolumn (kolejność w nagłówku wg kontraktu, nagłówek
wymagany; brak/duplikat/nieznana kolumna odrzuca plik):

```csv
unit_code,unit_name,level,technology,metric,value,unit,period_date,geography_type
TEST-FR-75-LAU-001,Testbourg Alpha,LAU,FTTH,COVERAGE_PCT,87.5,percent,2026-09-30,PREMISES
```

**JSON** — `{"rows":[...]}` (lub tablica wierszy); `geography_type` jest
opcjonalne i domyślnie `PREMISES`; każde pole wiersza ma typ string/number
zgodny z kontraktem; nieznane/duplikaty kluczy (także dokładne duplikaty w
JSON) są odrzucane (`unexpected_field`/`duplicate_field`).

Dozwolone wartości:

- `level`: `COUNTRY`, `NUTS`, `LAU`, `MUNICIPALITY`.
- `technology`: `FIXED`, `FTTH`, `FTTC`, `DSL`, `HFC`, `FWA`, `4G`, `5G`,
  `5G_SA`, `VHCN`, `GIGABIT`.
- `metric` i wymagana jednostka: `COVERAGE_PCT`/`TAKEUP_PCT` → `percent`
  (wartość 0–100), `PREMISES_COVERED`/`PREMISES_TOTAL` → `premises`,
  `MAX_DOWNLOAD_MBPS`/`MEDIAN_DOWNLOAD_MBPS` → `Mbps`.
- `geography_type`: `PREMISES`, `OUTDOOR`, `INDOOR` (domyślnie `PREMISES`).
- `period_date`: `YYYY-MM-DD`, rok **2015–2100**; `value` skończone ≥0;
  `unit_code` 1–100 znaków, `unit_name` 1–200 znaków (niepuste).
- Dozwolone są wyłącznie bezpieczne nazwy/agregaty. Kolumny/klucze `postcode*`,
  `address*`, `latitude`, `longitude`, `lat`, `lon`, `email`, `phone`,
  `contact*`, `operator_customer*`, `customer*`, `raw*` są odrzucane z
  `forbidden_pii_field` (wartości nigdy nie są echo-wane). Kolumna `name`
  (poza `unit_name`) jest odrzucana jako `unexpected_column`; właściwość
  `name` w areas GeoJSON jest ignorowana i nie zapisywana.

**Opcjonalne `--areas` GeoJSON** (licencjonowane granice LAU/gmina):

```json
{
  "type": "FeatureCollection",
  "features": [
    {
      "type": "Feature",
      "properties": {"unit_code": "TEST-FR-75-LAU-001", "unit_name": "Testbourg Alpha", "level": "LAU"},
      "geometry": {"type": "Polygon", "coordinates": [[[2.0, 48.0], [2.1, 48.0], [2.1, 48.1], [2.0, 48.1], [2.0, 48.0]]]}
    }
  ]
}
```

Wymagane właściwości `unit_code`, `unit_name`, `level`; geometria wyłącznie
`Polygon`/`MultiPolygon` z poprawnymi pierścieniami; błędy geometrii →
`invalid_geometry` i rollback całości. Dozwolona jest tylko geometria
agregatu jednostki; brak areas przy późniejszym imporcie zachowuje istniejącą
geometrię.

## Import, bramka, audyt i soft-delete

- Źródło musi istnieć; źródło niezatwierdzone/wyłączone/bez zgody blokuje
  zapis komunikatem `source gate blocked: <KEY>` (exit 1, zero zapisów).
  `--dry-run` waliduje plik i bramkę (DB-free lub z bazą), pokazuje
  podsumowanie JSON i nie zapisuje danych ani `network_import_runs`; jest
  dozwolony także dla źródeł pending/disabled w bibliotece (CLI `--source`
  przyjmuje wyłącznie cztery klucze paczek).
- Zapis w jednej transakcji: walidacja geometrii (`ST_IsValid`,
  `GeometryType`, `ST_SRID`) → `network_import_runs` (`RUNNING` →
  `SUCCEEDED`, `import_kind='COVERAGE'`, `dataset_name`/`dataset_version`,
  `file_sha256 = sha256(primary file bytes)`, liczniki
  `accepted/rejected/skipped/units/stats/deactivated`) → upsert
  `network_coverage_units` (`source_key`, `unit_code`, `level`,
  `country_code` z mapowania FR/GB/AT/PT, `ST_Multi(ST_MakeValid(...))`) i
  `network_coverage_stats` (`technology`, `metric`, `value`, `unit`,
  `period_date`, `geography_type`) → soft-delete tylko własnego źródła dla
  starszych `fetched_at` → commit. Duplikaty w pliku: pierwszy wygrywa,
  reszta `skipped`. Rollback (także `invalid_geometry`) nie zostawia wiersza
  audytowego (tylko `SUCCEEDED`, zero zapisów przy błędzie).
- Brak zmian w `network_sites`, `stations`, `external_sites`, trasach,
  energii ani innych tabelach. Brak zapisu komórek rastra/adresów/postcode.

Przykłady (owner `DATABASE_URL`, pliki syntetyczne):

```bash
DATABASE_URL="$OWNER_DATABASE_URL" network-coverage-import \
  --source ARCEP_COVERAGE --format csv --file test-fr.csv \
  --areas test-fr-areas.geojson --dataset-name arcep-test --dry-run

DATABASE_URL="$OWNER_DATABASE_URL" network-coverage-import \
  --source RTR_BROADBAND_ATLAS --format json --file test-at.json \
  --dataset-name rtr-test --dataset-version 2026-Q3
```

Nie uruchamiaj pobierania/scrapowania ARCEP/Ofcom/RTR/ANACOM w CI ani w
aplikacji. Agregację rastra AT 100×100 m i WMS PT wykonaj offline poza
repozytorium; do repo trafiają wyłącznie syntetyczne fixture. RTR: nie używaj
nieaktualnych kopii z licencją cc-by-sa — wiążące jest DCAT `CC BY 3.0 AT`.
ANACOM: używaj wyłącznie nowego zbioru z 2026-12-07 (CC BY 4.0), nie wpisu
2023. `IT_AGCOM_COVERAGE` pozostaje backlogiem kolejnej paczki po dodaniu
importera/fixture w PR (bez danych teraz).

## API i MVT

| Metoda | Ścieżka | Zakres i parametry |
| --- | --- | --- |
| `GET` | `/api/infra/v1/network/coverage` | `Page<NetworkCoverageUnitSummary>` (`items,total,limit,offset`). Filtry: `country` (ISO2), `technology`, `metric`, `level`, `source` (tylko 4 paczki), opcjonalnie `geography_type` (`PREMISES|OUTDOOR|INDOOR`), `period_date` (`YYYY-MM-DD`), `limit` 1–200 (domyślnie 50), `offset`. Domyślnie najnowszy okres per `(unit_id,technology,metric)` z preferencją `PREMISES` przy remisie; przy jawnym `period_date` dokładny filtr daty. Sort `value DESC, unit_name ASC` + tie-break. Wiersz: `unit_id,unit_code,unit_name,country_code,level,technology,metric,value,unit,period_date,geography_type,source_key,has_geometry` (geometria nigdy nie jest serializowana w JSON). |
| `GET` | `/api/infra/v1/network/coverage/packs` | Tablica `NetworkCoveragePackSummary` tylko dla approved+enabled paczek, posortowana `source_key ASC`: `source_key,country_code,license,attribution,terms_url,dataset_version,latest_period,unit_count,data_available`. Pola metadanych/`dataset_version`/`latest_period` są **nullable** (null → UI „Brak danych”/„—”). `dataset_version` pochodzi z najnowszego `SUCCEEDED` `network_import_runs(import_kind='COVERAGE')`; nigdy nie jest fabrykowany. UK = ISO2 `GB`. |
| `GET` | `/api/v1/analytics/network/coverage` | Filtry `country` (ISO2), `technology`. Odpowiedź: `generated_at,gated,available,country_code,packs,by_country,by_technology,by_source`. `by_country`: `country_code,country_name_pl,units,latest_period,technology_breakdown`; `by_technology`/breakdown: `technology,metric,unit,units,min_value,median_value,max_value,period_max,source_key`; `by_source`: `source_key,units,stats,latest_period,data_available`. Statystyki to **min / mediana (`percentile_cont(0.5)`) / max** z jawną jednostką — **bez nieważonej średniej**. `packs` pozostaje pełnym katalogiem zatwierdzonych paczek także przy filtrach; `available = !packs.is_empty()`, `gated = !available`. |

Doprecyzowania: `GET /network/coverage` zwraca **400** dla niepoprawnego lub
poza zakresem `limit` (`1–200`, bez clampowania) oraz waliduje `period_date`
jako ścisłe `YYYY-MM-DD`. Bez jawnego `period_date` ranking wybiera jeden
wiersz per `(unit_id, technology, metric)`: najnowszy okres, przy remisie
geografia `PREMISES`, potem `OUTDOOR`/`INDOOR` (`ELSE`), dalej wyższy `id`
(`id DESC`) — drugorzędne wiersze `geography_type` są więc ukryte, chyba że
podasz jawny filtr `geography_type` (ogranicza zbiór przed rankingiem); jawny
`period_date` wyłącza ranking i zwraca wszystkie pasujące wiersze. Mediana w
analytics jest liczona per grupa `(metric, unit, source_key)` (w breakdownie
kraju dodatkowo z `country_code` i `technology`, a globalnie z `technology`),
bez `level`; `units` to `count(DISTINCT unit_id)` i obejmuje poziomy jednostek
obecne w danych, więc min/mediana/max mieszają te poziomy bez ważenia. Do
analiz per poziom użyj listy z filtrem `level`.

Wszystkie trzy endpointy: sesja wymagana (401), GET bez CSRF, `as_of` → 400
`as_of is not supported for current data`, `Cache-Control: no-store`, błędy
`{error:{code,message}}`. Wszystkie złącza (units/stats/packs) sprawdzają
`source_catalog.enabled AND license_status='approved'` (+ zgoda gdy
wymagana); pending/disabled/inactive są ukryte. Uwaga: `NetworkCoverageTechStats`
zawiera addytywne pole `unit` (percent/premises/Mbps).

**MVT `network_coverage`**:
`GET /api/v1/map/tiles/network_coverage/{z}/{x}/{y}.mvt` — current-only,
minzoom 5, limit 2000, source-gated; tylko jednostki z `geom IS NOT NULL`
(choropleth per technologia; brak geometrii → tylko tabela). Properties:
`unit_id,unit_code,country_code,period_date,gigabit_pct,ftth_pct,5g_pct,
fwa_pct` (najnowszy `COVERAGE_PCT` per jednostka; simplify `0.02`/`0.005`/
`0.001` wg zoomu przed transformacją 3857). Parametr `coverageMetric`
(`gigabit|ftth|5g|fwa`, domyślnie `gigabit`; alias `coverage_metric`; pusty
traktowany jak brak; inny → 400
`coverageMetric must be one of gigabit, ftth, 5g, fwa`) jest walidowany w
API; frontend przełącza styl lokalnie według URL. `category`/`source`/`as_of`
→ 400. Warstwa `network-coverage` („Pokrycie krajowe”) domyślnie wyłączona,
z legendą technologii/% i notą `Brak danych ≠ brak zjawiska`.

## UI `/network` — „Pokrycie”

Zakładka `?tab=coverage` z URL-owned parametrami: `country` (ISO2),
`coverage_tech`, `coverage_metric`, `coverage_level`, `coverage_period`
(`YYYY-MM-DD`) — mapowanymi na API `country`, `technology`, `metric`,
`level`, `period_date`; paginacja `page` (50 wierszy). Sekcje: Pakiety źródeł
(karty z licencją, atrybucją, `dataset_version`, `latest_period`, `unit_count`,
statusem i linkiem `Regulamin`), Kraje, Technologie, Jednostki, Źródła.
Widoczne noty:

- `Dane zagregowane (LAU/gmina/kraj) — bez adresów, punktów, postcode i danych osobowych; brak pokrycia nie oznacza braku usługi.`
- Pieczęć atrybucji: `ARCEP (Licence Ouverte) · © Ofcom — Connected Nations (OGL v3.0) · Breitbandatlas © RTR-GmbH/Breitbandbüro (CC BY 3.0 AT) · ANACOM — GEO.ANACOM (CC BY 4.0)`.
- Pending/gated: źródła spoza czterech paczek (m.in. IT AGCOM, EU) pokazane
  jako „Oczekuje na zgodę”/„Brak danych” w Źródłach, bez danych w tabelach.
- Brak geometrii → etykieta „Brak geometrii”; brak metadanych pakietu →
  „Brak danych”/brak linku. UI nie renderuje adresów/postcode/geometrii/raw/
  PII ani surowych enumów. Źródła `IT_AGCOM_COVERAGE` i `EU_*` są widoczne w
  `/network` → Źródła z odpowiednim statusem i zerem danych.

## Testy i weryfikacja

```bash
(cd backend && sqlx migrate run)
./scripts/bootstrap-db-roles.sh && ./scripts/check-db-roles.sh
./scripts/check-source-catalog.sh

(cd backend && cargo test -p worker-runtime --test network_coverage_import)
(cd backend && cargo test -p worker-runtime --bin network-coverage-import)
set -a; . ./.env; set +a
(cd backend && cargo test -p worker-runtime --test network_coverage_import -- --ignored --test-threads=1)
(cd backend && cargo test -p api-server --test network_coverage_schema --test network_coverage_api --test network_coverage_gate -- --ignored)
(cd backend && cargo test -p api-server --test network_enrichment_tiles -- --ignored)
./scripts/tests/check-worker-cache-policy.sh
```

Testy syntetyczne: brak prawdziwych danych ARCEP/Ofcom/RTR/ANACOM/IT/EU,
brak postcode/adresów/współrzędnych/komórek rastra. W razie
`source gate blocked: <KEY>` sprawdź `source_catalog`; nie omijaj bramki.
