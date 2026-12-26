# Onboarding źródeł danych

Ten runbook jest obowiązkową listą kontrolną przed dodaniem albo włączeniem
nowego źródła danych w RF Platform. Każdy punkt trzeba odhaczyć w PR. Nowe
źródło startuje zawsze z `enabled = false` i `license_status = 'pending'`;
włączenie następuje dopiero po zamknięciu bramki prawnej, RODO i technicznej.
Polityka HTTP/cache/budżetów dla nowych workerów i CLI jest w
[`worker-http-cache.md`](worker-http-cache.md), pełny runbook warstwy
sieciowej (miasta, granice, obiekty, IXP, RODO, deklarowana pojemność) w
[`network-data.md`](network-data.md), a macierz dostępu/licencji/outreachu 39
przywróconych źródeł badawczych i procedura enable w
[`network-source-outreach.md`](network-source-outreach.md). Runbooki
domenowe Wave 7: [`network-routes.md`](network-routes.md),
[`network-bandwidth.md`](network-bandwidth.md),
[`network-routing.md`](network-routing.md),
[`network-outages.md`](network-outages.md),
[`network-coverage.md`](network-coverage.md),
[`network-facility-energy.md`](network-facility-energy.md),
[`network-history.md`](network-history.md),
[`network-admin.md`](network-admin.md).

## Bramka katalogu źródeł

`scripts/check-source-catalog.sh` sprawdza katalog `source_catalog` i jest
uruchamiany w CI w jobie `migrations-schema` w kroku `Check source catalog
gates`, po migracjach oraz bootstrapie ról. Skrypt preferuje
`OWNER_DATABASE_URL`, a gdy go nie ma, używa `DATABASE_URL`; nie wypisuje
adresu URL ani hasła i nie sprawdza wartości sekretów w środowisku. Korzysta
z `parse_database_url` i
`require_python3` z `scripts/lib-db.sh` oraz z `psql` z fallbackiem do
kontenera PostGIS. Na czystej zmigrowanej bazie wypisuje `source catalog ok`
i kończy się kodem 0; naruszenia zwracają czytelne linie z kluczem źródła i
nazwą reguły oraz kod 1.

Bramka wymaga:

- każde źródło z `enabled = true` ma `license_status = 'approved'`;
- każde źródło z `license_status = 'pending'` ma `enabled = false`;
- każde źródło z `enabled = true` ma niepusty `name`;
- dla kategorii spoza `UKE_PL` i `UKE_OPEN_DATA` wymagane są niepuste
  `license` oraz `attribution` (również dla źródeł wyłączonych);
- źródło z `license_status = 'approved'` i `auth_mode` z `FREE_KEY`,
  `RESTRICTED` albo `PAID` ma niepusty `api_key_env` (wartość zmiennej nie
  jest sprawdzana; sekret żyje wyłącznie w runtime);
- źródło z `category = 'NETWORK_INFRA'` ma niepuste `license`,
  `attribution`, `terms_url` oraz `privacy_review`
  (reguła `network_requires_license_attribution_terms_privacy`);
- źródło z `consent_required = true` i `license_status = 'approved'` ma
  niepusty `consent_reference` oraz ustawione `consent_date`
  (reguła `consent_required_requires_reference_and_date`).

Migracja `0060_network_source_gate.sql` przenosi `PEERINGDB` do
`approved`/`enabled` z `consent_required = false` na podstawie AUP
(niekomercyjne badania i analiza Internetu, wyłącznie oficjalne dzienne
snapshoty, allowlista pól biznesowych, bez kontaktów i raw). `EUROSTAT_GISCO`
oraz `GEONAMES`, `GHSL_UCDB`, `WIKIDATA` (migracja `0062`) również startują
jako `approved`/`enabled` z `consent_required = false`: GISCO na podstawie
zaakceptowanych 2026-12-18 warunków niekomercyjnych z widoczną atrybucją
`© EuroGeographics for the administrative boundaries`, GeoNames/GHSL na
podstawie CC BY 4.0, Wikidata na podstawie CC0; OSM pozostaje istniejącym
`approved`/`enabled` ODbL. Szczegóły, komendy i atrybucje:
[`network-data.md`](network-data.md).

Historyczne wyjątki seedów, których nie wolno kopiować dla nowych źródeł:
`MESHTASTIC` jest jedynym dozwolonym wierszem `enabled = true` z
`license_status = 'pending'` (stan z C6 jest przypięty przez
`scripts/check-schema.sql`) i tylko z dokładnymi wartościami historycznymi:
`license = 'Public MQTT; no explicit data licence; MeshMap.net code AGPL-3.0'`
oraz `attribution = 'Meshtastic MQTT via MeshMap.net (https://meshmap.net/)'`.
`BRANDMEISTER`, `FM_POLAND` i `SONDEHUB` mają historyczne `license = NULL` i
`attribution = NULL`, a `BRANDMEISTER_TALKGROUPS` ma `license = NULL` i
`attribution = 'Dane: BrandMeister'`; wyjątek obejmuje wyłącznie tę dokładną
parę wartości — zmiana lub nowa pusta wartość na tym samym kluczu włącza pełną
bramkę. Każdy inny wiersz, w tym nowy, musi spełniać wszystkie reguły.

## Kategoria `NETWORK_INFRA` i bramka pisemnej zgody (migracja 0060)

Migracja `0060_network_source_gate.sql` rozszerza `source_catalog` o kolumny
`consent_required boolean NOT NULL DEFAULT false`, `consent_reference text`
oraz `consent_date date`. `consent_reference` i `consent_date` są dowodem
wewnętrznym/licencyjnym: żyją wyłącznie w katalogu i repozytorium (migracja,
testy, runbook), nigdy w API, MVT, UI ani eksportach. Publiczne endpointy
katalogu mogą zwracać wyłącznie addytywne `consent_required`; nie wolno
selekcjonować ani serializować `consent_reference`.

- `NETWORK_INFRA` jest dozwoloną kategorią w `source_catalog` i
  `worker_catalog`; kategorie danych workera obejmują `NETWORK_CITIES`,
  `NETWORK_FACILITIES`, `NETWORK_ROUTES` i `SUBMARINE_CABLES`.
- Przykłady `consent_required = false`: `PEERINGDB` (AUP research/
  non-commercial, `approved`/`enabled`, bez bulk pass-on), `EUROSTAT_GISCO`
  (warunki niekomercyjne Eurostat/GISCO, zaakceptowane 2026-12-18,
  `approved`/`enabled`, widoczna atrybucja EuroGeographics), Wave 7 otwarte
  źródła (`OSM`, `EMODNET_HA`, `WIKIDATA`, `WORLD_BANK_BANDWIDTH`, `MLAB_NDT`,
  `OOKLA_OPEN`, `ITU_DATAHUB_BANDWIDTH`, `HELCOM_CABLES`, `PCH_IXP_DIRECTORY`, `OONI`,
  `RTR_BROADBAND_ATLAS`, `ANACOM_COVERAGE`, `WRI_POWER_PLANTS`,
  `ROUTEVIEWS`, `CLOUDFLARE_RADAR`, `ARCEP_COVERAGE`,
  `OFCOM_CONNECTED_NATIONS`, `WRI_AQUEDUCT`, `GLOBAL_SOLAR_ATLAS`,
  `GLOBAL_WIND_ATLAS`) oraz warunkowe `pending+disabled` bez zgody
  (`OPEN_FIBRE_DATA`, `RIPE_RIS`, `RIPESTAT`, `RPKI_RIPE`, `NLR_ESIF_BENCHMARKS`,
  `BGP_TOOLS`, `ISOC_PULSE`, `BEACONDB`, `CEF_TEN_T`, `EU_BROADBAND_COVERAGE`,
  `EU_DESI_DIGITAL_DECADE`, `EU_NATIONAL_COVERAGE`, `TOPOLOGY_ZOO`,
  `EU_EED_DC_REPORTING`). Dla nich nie wymaga się `consent_reference`/
  `consent_date`; wystarcza weryfikacja licencji/ToS/rejestracji i pełna
  checklista w PR. `consent_required = true` dotyczy m.in. `IODA`
  (pisemna zgoda Georgia Tech), `IXP_TRAFFIC_OPTIONAL` (umowa per IXP/IX-API),
  `CAIDA_AS_RANK`/`CAIDA_ITDK` (AUA), `TELEGEOGRAPHY`, `INFRAPEDIA`,
  `DATACENTER_MAP`, `SUBMARINE_NETWORKS`, `ITU_BBMAPS`, `IX_F_IXPDB`,
  katalogów komercyjnych (`BAXTEL`, `CLOUDSCENE`, `DATACENTERS_COM`,
  `FIBERLOCATOR`, `LIGHTSOURCE`, `VETRO_FIBERMAP`), `CLOUD_CDN_POPS`,
  `ITU_SNS` i `FACILITY_ENERGY_PUBLIC` — wszystkie pozostają
  `pending+disabled`, `enabled=false`, bez danych/workerów/importów.
- **Wave 7 — nowe kategorie/statusy/licencje.** `source_catalog` ma nowe
  źródła `NETWORK_INFRA` z licencjami **CC BY-NC 4.0** (`CLOUDFLARE_RADAR`),
  **CC BY-NC-SA 3.0/4.0** (`PCH_IXP_DIRECTORY` — dane API 3.0/strona 4.0,
  `OONI`, `OOKLA_OPEN`, `ITU_DATAHUB_BANDWIDTH` — ITU DataHub 3.0 IGO,
  wyłącznie niekomercyjnie/badawczo), **CC BY 3.0 AT** (`RTR_BROADBAND_ATLAS`, nie
  cc-by-sa/4.0), **CC BY 4.0** (`ANACOM_COVERAGE`, `WRI_*`, `GLOBAL_*_ATLAS`,
  `ROUTEVIEWS`, `WORLD_BANK_BANDWIDTH`, `MLAB_NDT` CC0, `HELCOM_CABLES`
  CC-BY), **Licence Ouverte** (`ARCEP_COVERAGE`, `EDF_DC_BENCHMARKS`),
  **OGL v3.0** (`OFCOM_CONNECTED_NATIONS`), **AUP** (`PEERINGDB`),
  **ODbL** (`OSM`), **CC BY-SA 4.0** (`OPENCELLID`, istniejący
  `approved+enabled` 0039 — crowdsourced/estymowane, opcjonalny kontekst
  komórkowy z notą jakościową/share-alike, nie regulator/5G, nie mieszać z
  UKE/pokryciem), **public domain** (`FCC_*`, `NATURAL_EARTH`), **CC0**
  (`Wikidata`, `OSPAR_ODIMS`). Wszystkie źródła `NETWORK_INFRA` muszą mieć
  niepuste `license`, `attribution`, `terms_url`, `privacy_review`; źródła
  warunkowe/przywrócone są wyłącznie seedami w `0063` (12 `approved+disabled`,
  27 `pending+disabled`: 10 false/17 true), `enabled=false`, bez danych,
  workerów i importów. Nie ma nowych `approved+enabled` poza listą 16 źródeł
  Wave 7 i istniejącymi Wave 6/`OPENCELLID`. Nie dodawaj zależności od źródeł
  przywróconych, nie scrapinguj i nie omijaj ToS/rejestracji; statusy i
  outreach: [`network-source-outreach.md`](network-source-outreach.md).
- **Nowe workery/CLI Wave 7:** `osm-network-routes`, `emodnet-ha-cables`,
  `cloudflare-radar` (token tylko env/Coolify
  `CLOUDFLARE_RADAR_API_TOKEN`; brak tokena = zero HTTP), DB-only
  `network-history-snapshot` (bez HTTP/cache, `HISTORY_RETENTION_DAYS` 730)
  oraz offline CLI `network-route-import`, `network-bandwidth-import`,
  `network-performance-import`, `network-routing-import`,
  `network-ixp-traffic-import`, `network-ooni-import`,
  `network-coverage-import`, `network-facility-context-import`. Wszystkie
  podlegają polityce [`worker-http-cache.md`](worker-http-cache.md) i
  allowliście `scripts/tests/check-worker-cache-policy.sh` (`95 scanned, 27
  allowlisted`). Brak danych/workerów/aplikacji Coolify dla źródeł
  `pending+disabled`/`approved+disabled` i przywróconych; `MLAB_NDT`/
  `OOKLA_OPEN` tylko offline CLI bez sekretów; brak `raw`/IP/UUID/adresów/
  postcode/komórek rastra/geometrii kafelków w DB/API/MVT/UI/eksporcie.
- **Procedura enable/outreach:** przed `license_status='approved'` i
  `enabled=true` (nowa migracja `UPDATE source_catalog`, nie edycja wdrożonej
  `0063`) zweryfikuj licencję/ToS/rejestrację i zapisz dowód w PR; dla
  `consent_required=true` uzupełnij `consent_reference` (1–500 znaków) i
  `consent_date` (YYYY-MM-DD). Przed włączeniem zweryfikuj w PR m.in.
  warunki RIPE (RIS/RIPEstat/RPKI), CAIDA (ASRank/ITDK), **ENTSO-E** (wyłącznie
  lista free re-use CC BY 4.0; reszta wymaga zgody Primary Owner), **EU EED**
  (tylko agregaty UE/państwa), **bgp.tools** (ToS/UA/credit), **IX-F/IXPDB**
  (AUP per IXP) oraz **Global Energy Monitor (GEM)** (mieszana licencja
  CC BY 4.0 + rekordy `TZ ID` CC BY-NC 4.0 i formularze pobrań offline); dodaj syntetyczne fixture (żadnych realnych
  danych przywróconego źródła), test bramki (`source gate blocked` vs
  approved+enabled+consent), adapter/import w PR i wpis w macierzy/runbooku/
  About/README. Nie przełączaj statusów automatycznie i nie dodawaj
  wyjątków allowlisty bez uzasadnienia.
- Źródło `NETWORK_INFRA` musi mieć niepuste `license`, `attribution`,
  `terms_url` i `privacy_review` — zarówno w bazie (constraint
  `source_catalog_network_meta_chk`), jak i w bramce
  `scripts/check-source-catalog.sh`. Projekt jest niekomercyjny/badawczy:
  nie scrapujemy, nie włączamy źródeł bez jasnej podstawy licencyjnej ani nie
  zapisujemy w repozytorium rzeczywistych danych, snapshotów, surowych
  payloadów, kontaktów, sekretów ani danych osobowych. Worker pobiera dane w
  runtime z oficjalnego źródła, minimalizuje pola (allowlista publicznych pól
  biznesowych) i odrzuca e-maile, telefony, osoby kontaktowe, notatki,
  adresy, IP, identyfikatory wewnętrzne oraz `raw`.
- Nowe źródło startuje `enabled = false`, `license_status = 'pending'`; jeśli
  wymaga pisemnej zgody, ustaw też `consent_required = true` bez
  `consent_reference`/`consent_date` do czasu jej uzyskania. Przejście na
  `approved` wymaga jednoczesnego ustawienia obu pól zgody; bramka
  `consent_required_requires_reference_and_date` i constraint
  `source_catalog_consent_chk` pilnują tej reguły.
- Bramkę źródła nadal egzekwuje para `enabled = true AND
  license_status = 'approved'`; `consent_required` jest dodatkowym dowodem
  zgody, a nie osobnym przełącznikiem danych. `scripts/tests/test-source-catalog-gate.sh`
  sprawdza czystą zmigrowaną bazę (w tym `PEERINGDB` i `EUROSTAT_GISCO` jako
  `approved`/`enabled`/`consent_required = false`) oraz odrzucenie
  tymczasowego źródła `pending` z `enabled = true`. Test Rust
  `source_catalog_consent.rs` (uruchamiany z `--ignored` na lokalnej bazie)
  sprawdza constrainty zgody i metadanych.
- Przed włączeniem nowego źródła/worker-a przetestuj ingest w trybie
  `--dry-run` (jeśli worker/ingestor go udostępnia) i upewnij się, że test nie
  zapisuje danych do bazy ani S3; dopiero potem włącz `enabled = true`.

## Lista kontrolna

### 1. Bramka prawna

- [ ] **Bramka prawna:** zidentyfikuj licencję lub regulamin źródła, potwierdź
      pisemną zgodę, jeśli jest wymagana, i zapisz w `source_catalog`: `key`,
      `name`, `category`, `license`, `attribution` (dokładny tekst),
      `terms_url`, `license_status` (`pending` → `approved` tylko po zgodzie),
      `privacy_review`, `consent_required`, `consent_reference`, `consent_date`,
      `data_freshness`, `stale_after_secs`, `refresh_interval_secs`,
      `daily_budget`, `auth_mode`, `api_key_env`. Źródło startuje
      `enabled = false`.
- [ ] `license_status = 'approved'` ustawiaj wyłącznie po zapisaniu pisemnej
      zgody albo potwierdzonych warunków licencji w tickecie i PR (link do
      zgody/regulaminu); przy braku zgody pozostaje `pending`, a źródło
      pozostaje wyłączone (`enabled = false`). Gdy zgoda pisemna jest
      wymagana, ustaw `consent_required = true` i przed `approved` zapisz
      niepusty `consent_reference` (maks. 500 znaków) oraz `consent_date`;
      constraint `source_catalog_consent_chk` odrzuci `approved` bez tych pól.
      Dla `NETWORK_INFRA` constraint `source_catalog_network_meta_chk` wymaga
      niepustych `license`, `attribution`, `terms_url` i `privacy_review`.
- [ ] `enabled = true` może pojawić się dopiero razem z
      `license_status = 'approved'`; źródło `pending` lub `rejected` nigdy nie
      jest włączone.
- [ ] Dla `auth_mode` wymagającego klucza (`FREE_KEY`, `RESTRICTED`, `PAID`)
      podaj nazwę zmiennej środowiskowej w `api_key_env`; nie wpisuj wartości
      sekretu do katalogu.

### 2. RODO

- [ ] Oceń, czy źródło zawiera dane osobowe lub wrażliwe; wynik oceny zapisz
      w `privacy_review` razem z zakresem przetwarzania i podstawą minimalizacji.
- [ ] Nie przechowuj i nie zwracaj pól kontaktowych, adresów prywatnych, IP
      ani surowych zgłoszeń społecznościowych; usuń je przed zapisem w workerze
      oraz z API, MVT, UI i eksportów.
- [ ] Udokumentuj minimalizację pól (co jest odrzucane, gdzie i jakim testem
      jest to pilnowane) w `privacy_review` i opisie PR.
- [ ] Dla źródeł społecznościowych zapewnij obsługę opt-outów przed każdym
      upsertem i opisz ją w runbooku oraz testach.

### 3. Architektura

- [ ] Użyj własnych tabel źródła z izolacją od UKE; dane zewnętrzne nie mogą
      nadpisywać ani mieszać się z `stations`, `station_channels` i
      `network_sites`.
- [ ] Worker umieść w `worker-runtime` (sieć, budżet, conditional GET,
      retencja i heartbeaty przez `fetch-runtime`) albo w `live-workers` dla
      strumieni czasu rzeczywistego; nie omijaj wspólnego engine'u budżetu.
- [ ] **Nowe źródło HTTP (worker lub CLI) musi przejść politykę
      [`worker-http-cache.md`](worker-http-cache.md):** stabilny zredagowany
      `request_key` per żądanie, conditional GET/hash (albo jawny wyjątek
      POST), budżet (`reserve_budget` raz na run + jawny `RequestCap` dla
      wielu żądań albo udokumentowany budżet per request), `record_success`/
      `record_not_modified`/`record_error`/`record_request_error` na każdej
      ścieżce, brak body/sekretów/presigned URL w `fetch_cache`, wpis w
      allowliście tylko z uzasadnieniem w PR oraz zielony
      `scripts/tests/check-worker-cache-policy.sh` (`--self-test` i pełny
      skan). Bez nowej migracji cache — reuse `0021_fetch_runtime.sql`.
      Dotyczy to też workerów Wave 7 (`osm-network-routes`,
      `emodnet-ha-cables`, `cloudflare-radar`); offline CLI (`network-*`) i
      DB-only `network-history-snapshot` to jawne wyjątki allowlisty. Dla nowych źródeł sieciowych używaj wspólnego
      gate'u `network_sources` (kolejność: Missing → Pending → Disabled →
      Pending consent → Approved) zamiast własnej kopii.
- [ ] Dodaj migrację schematu, seed `source_catalog` (`enabled = false`,
      `license_status = 'pending'`) i `worker_catalog` oraz wpis w
      `source_freshness`, jeśli źródło go wymaga.
- [ ] Zaktualizuj granty i ich weryfikację: `scripts/bootstrap-db-roles.sh`,
      `scripts/check-db-roles.sh`, `deploy/db/README.md` oraz odpowiednie
      asercje w `scripts/check-schema.sql`/`scripts/check-constraints.sql`.
- [ ] Zaktualizuj dokumentację operacyjną (`README.md`, `deploy/coolify.md`,
      ten runbook) i opisz nowe tabele, endpointy oraz worker.

### 4. API/MVT/UI

- [ ] Endpointy i warstwy MVT sprawdzają
      `source_catalog.enabled AND license_status = 'approved'`; źródło
      wyłączone, `pending` albo `rejected` zwraca brak danych (zgodnie z
      konwencją endpointu), nigdy wierszy.
- [ ] Jawnie rozróżnij semantykę current-only i `as_of` (jeśli obsługiwane);
      źródło current-only musi odrzucać `as_of` z czytelnym błędem.
- [ ] Nigdy nie zwracaj `raw`, surowych payloadów ani pól osobowych w API,
      MVT, UI ani eksportach.
- [ ] Popupy i linki pokazują atrybucję, licencję i `terms_url`; dodaj wariant
      UI „oczekuje na zgodę” dla źródła `pending`/wyłączonego, bez danych.
- [ ] Dodaj nową sekcję/etykietę interfejsu po polsku oraz tłumaczenia i
      spójne nazewnictwo w nawigacji i legendzie.

### 5. Testy

- [ ] Testy jednostkowe parserów źródła (poprawne wiersze, odrzucane pola
      wrażliwe, brak `raw`, granice i puste dane).
- [ ] Testy `#[sqlx::test]` albo ignored DB dla bramki: `disabled`/`pending`
      daje brak danych, izolacja od źródeł UKE i innych źródeł, brak `raw`,
      oraz zachowanie `enabled = true` + `license_status = 'approved'`.
- [ ] Testy tile/API (MVT i endpointy list/szczegółów) dla danych, gatingu i
      atrybucji licencji.
- [ ] Testy frontendu Vitest oraz Playwright na fixture: render sekcji,
      etykieta po polsku, atrybucja/licencja, wariant „oczekuje na zgodę”,
      axe bez naruszeń i brak poziomego overflow na wymaganych szerokościach.

### 6. Deploy

- [ ] Sekrety tylko w Coolify (`api_key_env` w katalogu wskazuje nazwę
      zmiennej; wartość jest wyłącznie w środowisku aplikacji Coolify). Nie
      umieszczaj sekretów w repozytorium, bazie, CI, logach ani `fetch_cache`.
- [ ] Ustaw kontaktowy user agent (np. `LIVE_USER_AGENT` dla live workers lub
      odpowiednik w workerze) zgodny z wymaganiami źródła.
- [ ] Budżet i interwał (`daily_budget`, `refresh_interval_secs`,
      `stale_after_secs`) są zgodne z regulaminem i nie przekraczają limitów
      źródła.
- [ ] Dodaj wpis źródła i workera w `README.md` oraz `deploy/coolify.md`.
- [ ] Zapewnij monitoring świeżości (`source_freshness`/heartbeaty) i audyt
      zmian katalogu (historia zmian w repo i przegląd PR; zmiany
      `source_catalog` przechodzą przez review).
- [ ] Jeśli źródło wymaga nowego worker-app w Coolify, opisz obraz, sekrety,
      brak publicznego portu i kolejność wdrożenia.

### 7. Definition of done

- [ ] `scripts/check-source-catalog.sh` przechodzi lokalnie (`make
      check-source-catalog` lub bezpośrednie uruchomienie), a CI wykonuje krok
      `Check source catalog gates`; `scripts/tests/test-source-catalog.sh` i
      `scripts/tests/test-source-catalog-gate.sh` przechodzą na lokalnej bazie.
- [ ] Dla `NETWORK_INFRA` i źródeł z `consent_required = true` sprawdzono
      constrainty w `scripts/check-constraints.sql` oraz test `--dry-run`
      ingestu bez zapisu danych; udokumentowano źródło i atrybucje w
      [`network-data.md`](network-data.md) (Wave 6) i odpowiednim runbooku
      Wave 7. Dla przywróconych źródeł badawczych potwierdzono brak danych/
      workerów/importów w repo oraz wpis w macierzy
      [`network-source-outreach.md`](network-source-outreach.md); dla
      `consent_required=true` zapisano `consent_reference`/`consent_date`
      tylko wewnętrznie.
- [ ] `./scripts/tests/check-worker-cache-policy.sh --self-test` i pełny skan
      są zielone, a nowe źródło HTTP jest opisane w
      [`worker-http-cache.md`](worker-http-cache.md).
- [ ] Pełne CI jest zielone, w tym testy DB, frontendu i docs.
- [ ] PR zawiera link do zapisanej zgody lub regulaminu/termów oraz
      potwierdzenie `license_status` i `privacy_review`.
- [ ] Wdrożenie jest manualne, zgodne z `deploy/coolify.md`, a smoke po
      wdrożeniu potwierdza gating, atrybucję, świeżość i brak `raw`.
