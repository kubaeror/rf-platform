# Głębia obiektów — energia, woda i kontekst energetyczny

Ten runbook opisuje tabele `network_facility_energy` i
`network_facility_context`, offline CLI `network-facility-context-import`,
endpointy `/api/infra/v1/network/facilities/{id}` i
`/api/v1/analytics/network/facility-depth` oraz panel szczegółu obiektu
(`/network?tab=facilities&facility=<id>`). Zasada nadrzędna: **nie szacujemy
brakujących danych**. Brak energii/PUE zwraca `Brak danych energii/PUE — nie
szacujemy.`, brak kontekstu: `Brak danych — nie szacujemy.` Wszystkie dane w
repo/testach są syntetyczne; brak `raw`, kontaktów, adresów, postcode i PII.
Macierz źródeł: [`network-source-outreach.md`](network-source-outreach.md).

## Źródła i statusy

| Źródło | Status | Licencja / zakres | Użycie |
| --- | --- | --- | --- |
| `EU_EED_DC_REPORTING` | `pending+disabled`, `consent_required=false` | EED Article 12 / Delegated Regulation (EU) 2024/1364 — baza UE publikuje **tylko agregaty UE/państwa**; dane per-facility są **poufne**; brak zweryfikowanego otwartego API/ToU; `https://energy.ec.europa.eu/topics/energy-efficiency/energy-efficiency-targets-directive-and-rules/energy-efficiency-directive/energy-performance-data-centres_en` | Brak danych w W7. Po weryfikacji ToU/outreach tylko agregaty kraj/UE; nigdy per-facility. |
| `WRI_AQUEDUCT` | `approved+enabled` | **CC BY 4.0**; „Source: WRI Aqueduct 4.0 (World Resources Institute, CC BY 4.0)”; `https://www.wri.org/aqueduct/faq` | `water-risk` → `WATER_RISK`; offline lookup basenowy po współrzędnych obiektu (`--dry-run`/CLI); bez PII/raw. |
| `GLOBAL_SOLAR_ATLAS` | `approved+enabled` | **CC BY 4.0** (World Bank/Solargis, wymagane warunki i atrybucja); „Data/information/map obtained from the Global Solar Atlas 2.0 (Solargis s.r.o. for World Bank Group/ESMAP, CC BY 4.0)”; `https://globalsolaratlas.info/support/terms-of-use` | `solar` → `SOLAR_PVOUT`; wyłącznie próbki rastrowe/punkty offline (PVOUT/GHI), **bez pełnego rastra** w repo. |
| `GLOBAL_WIND_ATLAS` | `approved+enabled` | **CC BY 4.0** (DTU/World Bank); „Data/information/map obtained from the Global Wind Atlas 4.0 (DTU Wind and Energy Systems/World Bank Group/ESMAP, CC BY 4.0)”; `https://globalwindatlas.info/en/about/TermsOfUse` | `wind` → `WIND_POWER_DENSITY`; wyłącznie próbki offline; bez pełnego rastra/PII. |
| `WRI_POWER_PLANTS` | `approved+enabled` | **CC BY 4.0**, **Global Power Plant Database v1.3.0 (2021)**, projekt nieaktualizowany od 2022; atrybucja `Global Energy Observatory, Google, KTH Royal Institute of Technology in Stockholm, Enipedia, World Resources Institute. 2021. Global Power Plant Database v1.3.0 (CC BY 4.0)`; `https://datasets.wri.org/datasets/global-power-plant-database` | Tylko kontekst odległości `POWER_PLANT_PROXIMITY` (km, `period_year=2021`, `DERIVED`) liczony offline z publicznych współrzędnych; **nie gwarancja przyłącza ani dostępnej mocy**, nie źródło energii per-obiekt. |
| `OSM` | `approved+enabled` (ODbL) | `© OpenStreetMap contributors (https://www.openstreetmap.org/copyright)` | `grid` → `GRID_PROXIMITY` (km, `DERIVED`) — **przybliżenie topologiczne**, nie gwarancja przyłącza/mocy; tylko bezpieczne pola, bez `contact:*`/osób/raw. |
| `GLOBAL_ENERGY_MONITOR` | `approved+disabled` | **CC BY 4.0**, **wyjątek: rekordy `TZ ID` (TransitionZero Solar Asset Mapper, Aug 2025) = CC BY-NC 4.0**; wyłącznie niekomercyjnie; formularze pobrań/akceptacja offline; `https://globalenergymonitor.org/creative-commons-license/`, `https://globalenergymonitor.org/download-data/` | Tylko opcjonalny kontekst energetyczny (nie inwentarz per-facility); brak danych teraz; rekordy TZ oznaczyć CC BY-NC 4.0. |
| `GREENCALCULUS_PUE_WUE` | `approved+disabled` | **CC BY 4.0**; benchmarki PUE (~105 wierszy/9 wydawców) i water (~165); `https://github.com/greencalculus/data-centre-pue-benchmarks` | Tylko benchmark kontekstowy, **nie inwentarz per-obiekt**; offline; brak danych teraz. |
| `EDF_DC_BENCHMARKS` | `approved+disabled` | **Licence Ouverte 2.0**; 2 obiekty Pacy/Noé; `https://opendata.edf.fr/datasets/performance-energetique-des-centres-de-donnees-edf` | Tylko benchmark kontekstowy, nie inwentarz per-facility; offline; brak danych teraz. |
| `NLR_ESIF_BENCHMARKS` | `pending+disabled`, `consent_required=false` | Warunki NREL/ESIF **do weryfikacji**; publiczne PUE timeseries; `https://www.nrel.gov/` | Weryfikacja NREL/ESIF w PR; potem tylko kontekst/benchmark; brak danych w repo. |
| `ENTSOE_TRANSPARENCY` | `approved+disabled` | **CC BY 4.0 tylko dla pozycji z listy free re-use (18.10.2023)**; reszta wymaga pisemnej zgody Primary Owner; `https://transparencyplatform.zendesk.com/hc/en-us/articles/40921911218961-Legal-Terms-and-Conditions` | Wyłącznie free-list w przyszłym grid context; reszta wykluczona bez zgody; brak danych teraz; nie używać per-facility. |
| `FACILITY_ENERGY_PUBLIC` | `pending+disabled`, **`consent_required=true`** | Licencja/consent per ujawnienie; brak jednego otwartego źródła; kontekst EED jak wyżej | Tylko **jawne publiczne ujawnienia** per obiekt po licencji/consent, z `source_url` i provenance; bez szacowania/scrapingu/danych w repo. |

`EU_EED_DC_REPORTING`, `NLR_ESIF_BENCHMARKS`, `FACILITY_ENERGY_PUBLIC`,
`GLOBAL_ENERGY_MONITOR`, `GREENCALCULUS_PUE_WUE`, `EDF_DC_BENCHMARKS` i
`ENTSOE_TRANSPARENCY` nie mają danych, workerów ani importów w W7 (seedy
`enabled=false`). Brak aplikacji Coolify dla tych źródeł.

## Format importu i CLI

```text
network-facility-context-import \
  --kind energy|water-risk|solar|wind|grid|power-plant \
  --source <KEY> --format csv|json --file <PATH> \
  --dataset-name <NAME> [--dataset-version <V>] [--dry-run]
```

- **`kind=energy`** (`source` dowolne approved+enabled+zgodne; w testach
  wyłącznie syntetyczne `TEST_ENERGY_DISCLOSURE`): CSV
  `facility_ref,metric,value,unit,period_year,provenance,source_url`; JSON
  `{"rows":[...]}` o tych samych polach (`source_url` może być `null`).
  - `metric` i jednostka (kanonikalizowane): `IT_POWER_KW`→`kW`,
    `TOTAL_POWER_MW`→`MW`, `ENERGY_KWH_YEAR`→`kWh/year`, `PUE`→`ratio`
    (wartość **≥1**), `WUE_L_PER_KWH`→`L/kWh`, `ERF`→`ratio`, `REF`→`ratio`,
    `WATER_M3_YEAR`→`m3`, `RACK_COUNT`→`racks`, `OCCUPANCY_PCT`→`percent`,
    `TIER`→`tier`.
  - `provenance`: `SOURCE`, `SELF_REPORTED`, `OPERATOR_DISCLOSURE`.
  - `period_year`: 2000–2100 (wymagane). `value`: skończone ≥0.
  - `source_url` (opcjonalny): http(s), ≤500 znaków, bez `@`/Credentials/
    whitespace/control/backslash, niepusty host (DB CHECK dodatkowo ≤500,
    `^https?://`, bez `@`).
- **`kind=water-risk|solar|wind`**: CSV
  `facility_ref,context_type,value,unit,period_year,provenance`; JSON
  `{"rows":[...]}`. `context_type` musi pasować do kind: `WATER_RISK` /
  `SOLAR_PVOUT` / `WIND_POWER_DENSITY`; `provenance` `SOURCE|DERIVED`;
  `period_year` opcjonalny (2000–2100 lub puste/null).
  - Jednostki: `WATER_RISK`: `score|ratio|index|percent|level`;
    `SOLAR_PVOUT`: `kWh/kWp/day`, `kWh/kWp/yr`, `kWh/m2/day`, `kWh/m2/year`
    (aliasy kanonikalizowane); `WIND_POWER_DENSITY`: `W/m2`.
  - Źródło: `WRI_AQUEDUCT`, `GLOBAL_SOLAR_ATLAS`, `GLOBAL_WIND_ATLAS`
    (para kind/source jest egzekwowana).
- **`kind=grid`** (źródło `OSM`): dedykowany CSV
  `facility_ref,distance_km,max_voltage_kv,period_year` (wymagane
  `facility_ref,distance_km`; opcjonalne `max_voltage_kv` walidowane ≥0, ale
  **niezapisywane**; `period_year` opcjonalny) lub JSON o tych polach;
  akceptowany też ogólny format context z `context_type='GRID_PROXIMITY'`.
  Zapis: `value=distance_km`, `unit='km'`, `provenance='DERIVED'`.
- **`kind=power-plant`** (źródło `WRI_POWER_PLANTS`): dedykowany CSV
  `facility_ref,distance_km,period_year,nearest_plant_id` (wymagane
  `facility_ref,distance_km`; `period_year` domyślnie **2021**;
  `nearest_plant_id` ignorowane/niezapisywane) lub JSON; akceptowany też
  format context z `context_type='POWER_PLANT_PROXIMITY'`. Zapis:
  `value=distance_km`, `unit='km'`, `period_year` (domyślnie 2021),
  `provenance='DERIVED'`.

Walidacja i bramka:

- Pliki z kolumnami/kluczami PII/raw/wolnego tekstu (kontakty, e-mail,
  telefon, adres, postcode, współrzędne, `notes`, `name`, `metadata`,
  `raw*`, `source_notes` itp.) są odrzucane (`forbidden_pii_field` /
  `unexpected_column` / `unexpected_field`) bez echo wartości.
- `facility_ref`: dodatni numeryczny `network_facilities.id` albo unikalny
  aktywny `external_id`. Brak/nieaktywny → `unresolved_facility` (wiersz
  pomijany); wiele aktywnych dopasowań → `ambiguous_facility` (pomijany).
  **Nigdy nie tworzymy obiektu.**
- Bramka przez wspólny `network_sources::check_source_gate_state`:
  brak źródła → `source not found: <KEY>`; pending/disabled/brak zgody/para
  kind-source niezgodna → `source gate blocked: <KEY>` (dotyczy też dry-run
  z bazą; DB-free dry-run CLI tylko parsuje i waliduje). `--dry-run` nie
  zapisuje niczego. `TEST_ENERGY_DISCLOSURE` jest wyłącznie syntetycznym
  źródłem testowym (nigdy produkcyjnym).
- Zapis transakcyjny: upsert `network_facility_energy`
  (`network_facility_energy_source_uq`) lub `network_facility_context`
  (`network_facility_context_uq`, `NULLS NOT DISTINCT`), soft-delete tylko
  własnego źródła (energy) lub źródła+`context_type` (context) starszych
  `fetched_at`, audyt `network_import_runs(import_kind='ENERGY',
  dataset_name/version, file_sha256, record_counts)`; zero zmian w innych
  tabelach. Duplikaty w pliku: pierwszy wygrywa; brak zaakceptowanych
  wierszy = błąd bez zapisów; mieszany plik importuje poprawne wiersze i
  raportuje odrzucone w `ImportSummary.errors`/`rejected`.

Przykłady (syntetyczne; owner `DATABASE_URL`):

```bash
# energia: FACILITY_ENERGY_PUBLIC jest pending+disabled — z ustawionym niepustym
# DATABASE_URL (także z .env) dry-run z bazą zwraca `source gate blocked:
# FACILITY_ENERGY_PUBLIC`. Puste DATABASE_URL= (nie `env -u`, które dotenvy
# ponownie uzupełni z .env!) wybiera DB-free dry-run: waliduje kontrakt CLI,
# parę kind/source i parser wiersza, bez bramki źródła i bez rozwiązywania
# obiektów w bazie. Zapis/import uruchom dopiero po przyszłym włączeniu źródła
# (approved+enabled+consent_reference/consent_date, np. w kontenerze bez .env).
DATABASE_URL= network-facility-context-import \
  --kind energy --source FACILITY_ENERGY_PUBLIC --format csv \
  --file test-energy.csv --dataset-name facility-energy-test --dry-run

# kontekst (Aqueduct/GSA/GWA/OSM/WRI GPPD — approved+enabled, owner DB)
DATABASE_URL="$OWNER_DATABASE_URL" network-facility-context-import \
  --kind power-plant --source WRI_POWER_PLANTS --format csv \
  --file test-power-plant.csv --dataset-name wri-gppd-2021
```

## API i UI

| Metoda | Ścieżka | Zakres |
| --- | --- | --- |
| `GET` | `/api/infra/v1/network/facilities/{id}` | `NetworkFacilityDetail` dla aktywnego gated obiektu (`404` gdy brak/nieaktywny/zgated; `400` dla id ≤0 lub `as_of`). Zawiera `facility` (bezpieczne pola), `energy` (max 100; `metric,value,unit,period_year,provenance,source_key,source_url`), `context` (max 50; `context_type,value,unit,period_year,provenance,source_key`), `attributions` (deduplikowane metadane licencji/atrybucji/terms; nullable), `notices`. `source_url` defensywnie walidowany do bezpiecznego http(s), inaczej `null`. Sort: energy `metric ASC, period_year DESC, source_key ASC, id`; context `context_type ASC, period_year DESC NULLS LAST, source_key ASC, id`. |
| `GET` | `/api/v1/analytics/network/facility-depth?country=&metric=` | `NetworkFacilityDepthAnalyticsResponse {generated_at,gated,available,reported_facilities,energy_metrics,context_metrics,by_country,by_source,notices}`. `metric` przyjmuje 16-wartościową sumę metryk energii + typów kontekstu (normalizacja case/trim, 400 dla innych). Statystyki per `metric,unit`: `count,min,median` (`percentile_cont(0.5)`),`max,period_max` (nullable dla kontekstu),`source_breakdown` — **bez średniej**. `available` jest oparte na wierszach (approved+enabled źródła z zerem danych → `available:false,gated:true`). `by_source` dynamiczne po filtrach; każdy emitowany wiersz pochodzi tylko z aktywnych gated wierszy energii/kontekstu, więc `data_available` jest `true` z konstrukcji (pole kontraktu; brak wiersza = brak wpisu). |

Kanoniczna allowlista `metric` facility-depth to jedna wspólna lista 16
wartości (walidacja normalizuje trim/case, inna wartość → 400): energia (11)
`IT_POWER_KW`, `TOTAL_POWER_MW`, `ENERGY_KWH_YEAR`, `PUE`, `WUE_L_PER_KWH`,
`ERF`, `REF`, `WATER_M3_YEAR`, `RACK_COUNT`, `OCCUPANCY_PCT`, `TIER`;
kontekst (5) `GRID_PROXIMITY`, `WATER_RISK`, `SOLAR_PVOUT`,
`WIND_POWER_DENSITY`, `POWER_PLANT_PROXIMITY`. Walidacja i komunikat błędu
używają tej samej listy.

Dokładna kolejność `notices` (backend i UI):
1. `Brak danych energii/PUE — nie szacujemy.` — gdy `energy` puste;
2. `Odległość do sieci OSM jest przybliżeniem topologicznym, nie gwarancją przyłącza.` — gdy w wyniku jest `GRID_PROXIMITY`;
3. `Odległość do najbliższej elektrowni (WRI GPPD v1.3.0, 2021) to kontekst — nie gwarancja przyłącza ani dostępnej mocy.` — gdy w wyniku jest `POWER_PLANT_PROXIMITY`.

Wszystkie endpointy: sesja wymagana (401), GET bez CSRF, `as_of` → 400
`as_of is not supported for current data`, `Cache-Control: no-store`, błędy
`{error:{code,message}}`. Każde złącze (obiekt, energia, kontekst, źródła
atrybucji) sprawdza aktywność + `enabled AND license_status='approved'` +
zgodę gdy wymagana; ukryte źródła nie trafiają do szczegółu, analityki,
`by_source` ani `source_breakdown`.

UI: panel szczegółu obiektu w `/network?tab=facilities&facility=<id>`
(URL-owned `facility`; przycisk „Szczegóły” w liście obiektów, zamknięcie
zachowuje filtry/stronę/tab). Sekcje: podsumowanie obiektu (typ/status/
operator/miasto/kraj/precyzja/liczby/źródło), noty backendu (`role="note"`),
„Energia i woda” (metryka, wartość+jednostka+rok, badge provenance,
`source_url` przez `safeExternalUrl`), „Kontekst energetyczny i wodny”,
„Atrybucje” (licencja/atrybucja/link terms). Puste: `Brak danych energii/PUE
— nie szacujemy.` oraz `Brak danych — nie szacujemy.`; bez koordynatów
obiektu w panelu, bez `raw`/PII, bez surowych enumów. Map path context
sources: `WRI_AQUEDUCT`, `GLOBAL_SOLAR_ATLAS`, `GLOBAL_WIND_ATLAS`,
`WRI_POWER_PLANTS`, `OSM` (atrybucje aktywne tylko przy włączonej warstwie).

## Testy i weryfikacja

```bash
(cd backend && sqlx migrate run)
./scripts/bootstrap-db-roles.sh && ./scripts/check-db-roles.sh
./scripts/check-source-catalog.sh

(cd backend && cargo test -p worker-runtime --test network_facility_context_import)
(cd backend && cargo test -p worker-runtime --bin network-facility-context-import)
set -a; . ./.env; set +a
(cd backend && cargo test -p worker-runtime --test network_facility_context_import -- --ignored --test-threads=1)
(cd backend && cargo test -p api-server --test network_facility_context_schema --test network_facility_context_api --test network_facility_context_gate -- --ignored)
./scripts/tests/check-worker-cache-policy.sh
```

Fixture są syntetyczne (`fac:alpha`/`fac:beta`, `example.test` URL-e); brak
rzeczywistych ujawnień, danych operatorów, PII ani raw. Po przyszłym
włączeniu `FACILITY_ENERGY_PUBLIC` wymagane są `consent_reference`/
`consent_date`, wpis w PR, syntetyczne fixture i testy bramki — patrz
[`network-source-outreach.md`](network-source-outreach.md).
