# Dostęp, licencje i outreach przywróconych źródeł sieciowych

Ten runbook jest macierzą dostępu i outreachu dla przywróconych źródeł
badawczych Wave 7 (migracja `0063_network_backbone.sql`). Uzupełnia
[`network-data.md`](network-data.md) i [`source-onboarding.md`](source-onboarding.md).
Zasada nadrzędna: **projekt jest niekomercyjny/badawczy, ale research nie
uchyla automatycznie licencji ani ToS**. Nie wolno scrapować portali, omijać
rejestracji, płatności ani limitów API, kopiować danych do repozytorium,
testów, logów ani bazy bez potwierdzonej podstawy licencyjnej i przejścia
bramki źródła. Wszystkie testy i fixture są wyłącznie syntetyczne.

Stan na 2026-12-18 (schemat 63). Pełny zapis decyzji i niejasności:
`2026-12-18-network-layer-research.md` §2.6 oraz
`2026-12-18-network-source-license-ambiguities.md`.

## Bilans seedów i znaczenie statusów

W migracji `0063` dodano **39 nowych seedów** `NETWORK_INFRA`
(`enabled=false`, bez danych, workerów, importów i zależności):

- **12 `approved+disabled`**, `consent_required=false`: `IT_AGCOM_COVERAGE`,
  `OSPAR_ODIMS`, `ICES_DATA`, `UNEP_MAP`, `GLOBAL_ENERGY_MONITOR`,
  `FCC_FSS`, `FCC_SUBMARINE_LANDING_LICENSES`, `GREENCALCULUS_PUE_WUE`,
  `EDF_DC_BENCHMARKS`, `ENTSOE_TRANSPARENCY` (wyłącznie lista free re-use),
  `MARINE_REGIONS`, `NATURAL_EARTH`.
- **27 `pending+disabled`**, w tym **10 z `consent_required=false`**:
  `RPKI_RIPE`, `NLR_ESIF_BENCHMARKS`, `BGP_TOOLS`, `ISOC_PULSE`,
  `BEACONDB`, `CEF_TEN_T`, `EU_BROADBAND_COVERAGE`,
  `EU_DESI_DIGITAL_DECADE`, `EU_NATIONAL_COVERAGE`, `TOPOLOGY_ZOO` oraz
  **17 z `consent_required=true`**: `TELEGEOGRAPHY`, `INFRAPEDIA`,
  `DATACENTER_MAP`, `SUBMARINE_NETWORKS`, `ITU_BBMAPS`, `IX_F_IXPDB`,
  `BAXTEL`, `CLOUDSCENE`, `DATACENTERS_COM`, `FIBERLOCATOR`,
  `LIGHTSOURCE`, `VETRO_FIBERMAP`, `CAIDA_AS_RANK`, `CAIDA_ITDK`,
  `CLOUD_CDN_POPS`, `ITU_SNS`, `FACILITY_ENERGY_PUBLIC`.

Poza 39 przywróconymi seedami migracja `0063` dodaje **16 nowych
`approved+enabled`** źródeł (`WORLD_BANK_BANDWIDTH`, `ITU_DATAHUB_BANDWIDTH`, `MLAB_NDT`, `OOKLA_OPEN`,
`HELCOM_CABLES`, `PCH_IXP_DIRECTORY`, `OONI`, `RTR_BROADBAND_ATLAS`,
`ANACOM_COVERAGE`, `WRI_POWER_PLANTS`, `CLOUDFLARE_RADAR`, `ROUTEVIEWS`,
`ARCEP_COVERAGE`, `OFCOM_CONNECTED_NATIONS`, `WRI_AQUEDUCT`,
`GLOBAL_SOLAR_ATLAS`, `GLOBAL_WIND_ATLAS`) i **6 nowych warunkowych
`pending+disabled`**: `OPEN_FIBRE_DATA`, `RIPE_RIS`, `RIPESTAT`,
`EU_EED_DC_REPORTING` (`consent_required=false`) oraz `IODA` i
`IXP_TRAFFIC_OPTIONAL` (`consent_required=true`). Razem **61 nowych seedów w
`0063`** = 39 przywróconych + 16 `approved+enabled` + 6 warunkowych
`pending+disabled`.

**7 istniejących/planowanych statusów**: tylko `OPENCELLID` jest istniejący
(`approved+enabled` z `0039`, bez nowego seedu w `0063`); pozostałe 6
(`OPEN_FIBRE_DATA`, `RIPE_RIS`, `RIPESTAT`, `EU_EED_DC_REPORTING` z
`consent_required=false`; `IODA`, `IXP_TRAFFIC_OPTIONAL` z
`consent_required=true`) są nowymi seedami `pending+disabled` w migracji
`0063`.

Poza seedami:

- **OpenInfraMap** — wyłącznie wizualizacja OSM (ODbL, istniejący `OSM`);
  nie scrapować kafelków.
- **OpenGridWorks / PeeringDB viz** — wpisy informacyjne bez własnych praw
  (PeeringDB przez istniejący `PEERINGDB` AUP).
- **Kopie/scrapy GitHub/Kaggle** — `rejected as primary`, wyłącznie
  comparison-only po weryfikacji pierwotnej licencji i pochodzenia; nie są
  źródłem importu.

| Status | Znaczenie |
| --- | --- |
| `approved+disabled` | Licencja znana i akceptowalna dla zakresu niekomercyjnego/badawczego, ale źródło jest opcjonalnym backlogiem: brak adaptera/importu lub celowo tylko kontekst. `enabled=false`, zero danych. |
| `pending+disabled` | Wymaga weryfikacji licencji/ToS/rejestracji/umowy/outreachu w PR. `enabled=false`, zero danych. |
| `consent_required=true` | Przed `approved+enabled` wymagane wewnętrzne `consent_reference` (1–500 znaków) i `consent_date` (dowód umowy/AUA/pisemnej zgody/outreachu). Nigdy nie trafiają do API/UI/eksportu. |
| `consent_required=false` | Wystarczy weryfikacja licencji/ToS/rejestracji i pełna lista kontrolna w PR (bez domyślnej pisemnej zgody). |

Bramka danych to zawsze `enabled = true AND license_status = 'approved'`
plus kompletne `consent_reference`/`consent_date` dla `consent_required=true`.
Publiczny katalog (`/network` → Źródła, `/about`) może zwrócić wyłącznie
`consent_required`; dowód zgody jest wewnętrzny.

## Macierz źródeł

Kolumna „Dostęp/outreach” podaje wyłącznie oficjalne strony/regulaminy z
seedów 0063 i raportu badawczego. **Nie wymyślaj adresów e-mail** — używaj
wyłącznie kontaktu opublikowanego na oficjalnej stronie źródła lub w jego
regulaminie.

### RESEARCH-OPEN / OPTIONAL — `approved+disabled`

| Source key | Co daje / ograniczenie | Dostęp, URL, licencja, outreach | Seed/status, `enabled=false` | `consent_required` | Import / działanie |
| --- | --- | --- | --- | --- | --- |
| `IT_AGCOM_COVERAGE` | Mapy/raporty pokrycia Włoch (fixed/mobile/FWA; agregaty gminne/prowincjonalne/regionalne); brak realnych danych | CC BY 4.0; T&C `https://www.agcom.it/termini-e-condizioni`; pobrania `https://geo.agcom.it/opendata`; atrybucja „BroadbandMap di Agcom — Autorità per le garanzie nelle comunicazioni (CC BY 4.0)”. Potwierdzić T&C/atrybucję przy paczce IT. | `approved+disabled` | `false` | Backlog kolejnej paczki `network-coverage-import` (FR/UK/AT/PT bez zmian); po importerze/fixture w PR można włączyć; teraz zero danych; [`network-coverage.md`](network-coverage.md). |
| `OSPAR_ODIMS` | OSPAR ODIMS/OAP: warstwy morskie/środowiskowe; **brak potwierdzonej warstwy kabli telekom.** | ODIMS CC0 1.0 (`https://odims.ospar.org/en/data_policy`); OAP CC BY 4.0 per dataset/metadane. | `approved+disabled` | `false` | Tylko opcjonalny kontekst po weryfikacji metadanych konkretnej warstwy w PR; offline, bez scrapingu. |
| `ICES_DATA` | ICES fisheries/oceanografia/bioróżnorodność; **brak warstwy kabli**; wyjątki restricted per dataset | CC BY 4.0 dla publicznych danych, wyjątki per dataset; `https://www.ices.dk/`. | `approved+disabled` | `false` | Weryfikacja per dataset w PR; offline kontekst/backlog; bez scrapingu. |
| `UNEP_MAP` | UNEP/MAP InfoMAP/KMAP — dane morskie; **brak warstwy kabli**; wyjątki third-party/restricted | Decision IG.25/10: CC BY 4.0 dla oficjalnie opublikowanych danych, wyjątki third-party/restricted; `https://www.unep.org/unepmap/`. | `approved+disabled` | `false` | Weryfikacja per dataset w PR; offline kontekst/backlog; bez scrapingu. |
| `GLOBAL_ENERGY_MONITOR` | Trackery energii (GIPD/GIPT); rekordy `TZ ID` (TransitionZero Solar Asset Mapper, Aug 2025) mają inną licencję | CC BY 4.0, **wyjątek: rekordy `TZ ID` = CC BY-NC 4.0**; `https://globalenergymonitor.org/creative-commons-license/`, `https://globalenergymonitor.org/download-data/`; formularze pobrań mogą wymagać akceptacji/e-maila. | `approved+disabled` | `false` | Ręczne/offline pobranie przez dozwolony formularz; oznaczyć rekordy TZ jako CC BY-NC 4.0; tylko kontekst energetyczny, nie inwentarz per-facility; bez scrapingu/danych w repo. |
| `FCC_FSS` | FCC Fixed-Satellite Service Earth Stations: US-only/CONUS, brak pokrycia Europy | Public Domain (U.S. Government), Socrata `https://opendata.fcc.gov/d/acbv-jbb4`; część API wymaga CORES basic auth. | `approved+disabled` | `false` | Opcjonalny kontekst/gateway US-only; offline/cytowanie, bez scrapingu/danych w repo. |
| `FCC_SUBMARINE_LANDING_LICENSES` | FCC submarine cable landing licenses (USA/transatlantyckie); brak czystego API i punktów europejskich | Public Domain USA (weryfikować per dokument); `https://www.fcc.gov/research-reports/guides/submarine-cable-landing-licenses`. | `approved+disabled` | `false` | Ręczne cytowanie/offline po weryfikacji dokumentu; opcjonalny przyszły kontekst US-only; bez scrapingu/danych w repo. |
| `GREENCALCULUS_PUE_WUE` | Benchmarki PUE (~105 wierszy/9 wydawców) i water (~165); zagregowane, nie inwentarz per-facility | CC BY 4.0; `https://github.com/greencalculus/data-centre-pue-benchmarks`, `https://github.com/greencalculus/data-center-water-benchmarks`. | `approved+disabled` | `false` | Tylko benchmark kontekstowy (nie per-obiekt); ewentualny offline CLI w przyszłości; bez danych teraz. |
| `EDF_DC_BENCHMARKS` | EDF Open Data: 2 obiekty (Pacy/Noé), benchmark PUE/WUE | Licence Ouverte 2.0; `https://opendata.edf.fr/datasets/performance-energetique-des-centres-de-donnees-edf`. | `approved+disabled` | `false` | Tylko kontekst/benchmark (nie inwentarz per-facility); offline; bez danych teraz. |
| `ENTSOE_TRANSPARENCY` | ENTSO-E Transparency Platform: dane rynku energii; **tylko pozycje z listy free re-use (18.10.2023) = CC BY 4.0**, reszta wymaga zgody Primary Owner | ToU/lista: `https://transparencyplatform.zendesk.com/hc/en-us/articles/40921911218961-Legal-Terms-and-Conditions`; atrybucja „Source: ENTSO-E Transparency Platform”; API token/rejestracja. | `approved+disabled` | `false` — **zakres wyłącznie free-list** | Przyszły opcjonalny grid context tylko z listy free re-use; pozycje poza listą wykluczone do czasu pisemnej zgody Primary Owner (outreach przez platformę/Contact); bez danych teraz. |
| `MARINE_REGIONS` | Marine Regions EEZ/TS/CZ — kontekst morski | CC BY 4.0, atrybucja VLIZ + DOI; `https://www.marineregions.org/disclaimer.php`; nie rehostować plików źródłowych, nie używać prawnie/nawigacyjnie. | `approved+disabled` | `false` | Opcjonalny kontekst/backlog offline; bez danych w repo teraz. |
| `NATURAL_EARTH` | Natural Earth coastline/context | Public domain; `https://www.naturalearthdata.com/about/terms-of-use/`. | `approved+disabled` | `false` | Opcjonalny kontekst/backlog offline; bez danych w repo teraz. |

### RESEARCH-CONDITIONAL — `pending+disabled`, `consent_required=false`

| Source key | Co daje / ograniczenie | Dostęp, URL, licencja, outreach | Seed/status, `enabled=false` | `consent_required` | Import / działanie |
| --- | --- | --- | --- | --- | --- |
| `RPKI_RIPE` | RIPE NCC RPKI ROA/RRDP do lokalnej walidacji badawczej; `rpki_status` w core pozostaje `UNKNOWN` | RIPE NCC Certification Repository/Publish-in-Parent T&C (2025-11-13): walidacja/badania naukowe dozwolone, inne/komercyjne/marketing zabronione, brak redystrybucji, RIPE IP pisemnie; `https://rpki.ripe.net/`, `https://ftp.ripe.net/rpki/`, T&C `https://www.ripe.net/manage-ips-and-asns/resource-management/rpki/legal/ripe-ncc-certification-repository-terms-and-conditions/`. | `pending+disabled` | `false` | Po akceptacji T&C i przeglądzie prawnym tylko lokalne/offline walidacje badawcze; **bez publicznego API/MVT/redystrybucji**; brak danych w repo; [`network-routing.md`](network-routing.md). |
| `NLR_ESIF_BENCHMARKS` | NREL/ESIF publiczne PUE timeseries (benchmark, nie per-facility) | Warunki serwisu **do weryfikacji**; DNS/ESIF niepotwierdzony w badaniu; `https://www.nrel.gov/`. | `pending+disabled` | `false` | Najpierw weryfikacja NREL/ESIF terms i dostępności w PR; potem tylko kontekst/benchmark; bez danych w repo. |
| `BGP_TOOLS` | bgp.tools API/bulk BGP (`table.txt`/`table.jsonl`, `asns.csv`); aktualizacja ~30 min | Brak formalnej otwartej licencji; wymagany identyfikujący User-Agent, credit, zakaz scrapingu HTML/cache/redystrybucji/resale; `https://bgp.tools/kb/api`. | `pending+disabled` | `false` | Po akceptacji ToS/UA/credit i przeglądzie prawnym tylko offline/agregaty badawcze; RouteViews pozostaje źródłem BGP rdzenia; brak danych w repo. |
| `ISOC_PULSE` | ISOC Pulse API: zagregowane wskaźniki dostępności/rozwoju Internetu; Bearer token; tylko agregaty bez PII | T&C: wyłącznie niekomercyjne, tylko zagregowane, zakaz re-sprzedaży/redystrybucji/sub-licencji, atrybucja „Provided by Internet Society”; token/konto; `https://pulse.internetsociety.org/terms`. | `pending+disabled` | `false` | Po rejestracji/tokenie (env `ISOC_PULSE_TOKEN`, nigdy w repo) i weryfikacji endpointów tylko agregaty kraj/ASN; bez redystrybucji/raw; backlog. |
| `BEACONDB` | Crowdsourced/estymowane obserwacje komórek (podobne do OpenCelliD); jakość/przybliżenie | Licencja/ToS **do weryfikacji** (nie zakładać CC BY-SA); `https://beacondb.net/`. | `pending+disabled` | `false` | Weryfikacja T&C/licencji i jakości przed jakimkolwiek użyciem; tylko opcjonalny kontekst komórkowy (nie regulator/5G); bez scrapingu/danych w repo. |
| `CEF_TEN_T` | CEF Digital/TEN-T/5G corridors — listy projektów/korytarzy; **brak otwartego bulk zbioru planowanych tras** | Strony/raporty KE; warunki ponownego użycia per dokument; `https://digital-strategy.ec.europa.eu/en/policies/cef-digital`. | `pending+disabled` | `false` | Tylko kontekst/cytowanie po weryfikacji per dokument; nie tworzyć tabeli planowanych tras; brak danych w repo. |
| `EU_BROADBAND_COVERAGE` | EU Broadband Coverage/DESI/EU Open Data Portal — kontekst pokrycia UE; brak jednego otwartego bulk zbioru | Per-dataset/per-document licencja do weryfikacji (EU Open Data Portal); `https://data.europa.eu/en`; outreach przez portal. | `pending+disabled` | `false` | Weryfikacja licencji konkretnego zbioru w PR; ewentualny przyszły import tylko agregatów LAU/gmina; brak danych w repo. |
| `EU_DESI_DIGITAL_DECADE` | DESI/Digital Decade — wskaźniki/raporty kontekstowe UE | Per-document/Eurostat licencja do weryfikacji; `https://digital-decade-desi.digital-strategy.ec.europa.eu/`. | `pending+disabled` | `false` | Tylko kontekst/cytowanie po weryfikacji licencji; brak danych w repo. |
| `EU_NATIONAL_COVERAGE` | Portale pokrycia DE BNetzA, ES, IE ComReg, NL, BE BIPT, PL UKE, Nordics — backlog krajowy | Licencje/ToS per kraj do weryfikacji/outreachu przez portal krajowy; brak jednej licencji; `https://data.europa.eu/en`. | `pending+disabled` | `false` | Per-kraj weryfikacja licencji/outreach przed przyszłym pakietem; bez scrapingu/danych w repo; cztery paczki FR/UK/AT/PT bez zmian. |
| `TOPOLOGY_ZOO` | Internet Topology Zoo — historyczne mapy topologii, często nieaktualne | Licencja per zbiór **do weryfikacji**; `http://www.topology-zoo.org/`. | `pending+disabled` | `false` | Po weryfikacji licencji tylko porównanie historyczne/badawcze; nie bieżąca warstwa; brak importu w W7. |

### RESEARCH-CONDITIONAL / OUTREACH — `pending+disabled`, `consent_required=true`

| Source key | Co daje / ograniczenie | Dostęp, URL, licencja, outreach | Seed/status, `enabled=false` | `consent_required` | Import / działanie |
| --- | --- | --- | --- | --- | --- |
| `TELEGEOGRAPHY` | Submarine Cable Map: kable/landingi/właściciele/RFS/długość; stare repo CC BY-NC-SA nie jest źródłem pierwotnym | Licencja komercyjna/płatna roczna; **research access można wynegocjować przez outreach**; `https://www2.telegeography.com/license-geocoded-map-data`, `https://www.submarinecablemap.com/`; brak scrapingu. | `pending+disabled` | `true` | Zapytać o licencję badawczą/non-commercial (pola, retencja, prawo wyświetlania pochodnych) przez formularz/licencję; po umowie opcjonalny `network-route-import` (JSON/GeoJSON/CSV) z syntetycznymi fixture; brak danych w repo. |
| `INFRAPEDIA` | Infrapedia: kable/landingi/fiber/DC/IXP; MIT tylko kodu API, brak licencji danych | Brak publicznej licencji danych; wymagana umowa/partnerski research account; `https://www.infrapedia.com/`, `https://www.infrapedia.com/faq`, `https://github.com/infrapedia/api-infrapedia`; brak scrapingu. | `pending+disabled` | `true` | Outreach/partnerski dostęp → po umowie import licencjonowanego eksportu CLI; brak danych w repo. |
| `DATACENTER_MAP` | Data Center Map: katalog DC/kolokacji/fiber; ToS **zakazuje scrapingu/cache/programmatic retrieval** | Brak otwartej licencji; umowa/API/płatny eksport; `https://www.datacentermap.com/legal/terms`. | `pending+disabled` | `true` | Outreach/licencja przez oficjalny kontakt/ToS → po umowie offline import do obiektów; brak scrapingu/danych w repo. |
| `SUBMARINE_NETWORKS` | Submarine Networks: redakcyjny katalog/wiadomości o kablach/landingach | Prawa autorskie/ToS; `https://www.submarinenetworks.com/en/terms-of-use`; brak otwartej licencji; wymagana zgoda/licencja. | `pending+disabled` | `true` | Prośba o zgodę/cytat metadanych lub licencjonowany katalog przez stronę/ToS; tylko ręczne/offline po zgodzie; brak scrapingu/danych w repo. |
| `ITU_BBMAPS` | ITU Broadband Maps/Interactive Transmission Map/DataHub: węzły/trasy/wskaźniki; część publiczna, pełna pod TIES/płatna | Brak otwartej licencji danych; regulamin ITU/TIES; `https://bbmaps.itu.int/`, `https://www.itu.int/en/ITU-D/Technology/Pages/InteractiveTransmissionMaps.aspx`; wymagany wniosek/umowa. | `pending+disabled` | `true` | Konto TIES/wniosek/umowa przez ITU → ewentualny import GeoJSON/CSV przez CLI po zatwierdzeniu; OFDS otwartą alternatywą; brak scrapingu/danych w repo. |
| `IX_F_IXPDB` | IX-F/Euro-IX IXPDB: listy członków/lokalizacje/sprzęt; schema zawiera kontakty (do odrzucenia) | Schema open (licencja repo do weryfikacji), AUP restrykcyjne: `https://ixpdb.euro-ix.net/en/ix-f/acceptable-use-policy/`; poza Internet operational/za zgodą, zakaz target advertising/bulk pass-on; per-IXP weryfikacja/zgoda; `https://github.com/euro-ix/json-schemas`, `https://db.ix-f.net/`. | `pending+disabled` | `true` | Outreach/weryfikacja AUP per IXP → po zgodzie opcjonalny CLI katalogowy bez `contact_email`/`contact_phone`/raw; PCH+PeeringDB pokrywają rdzeń; brak scrapingu/danych w repo. |
| `BAXTEL` | Baxtel: komercyjny katalog DC/kolokacji/fiber; brak otwartej licencji | Subskrypcja/API/umowa/outreach; `https://baxtel.com/`. | `pending+disabled` | `true` | Outreach/umowa przez oficjalny kontakt → po licencji offline import eksportu z bezpiecznymi polami; brak scrapingu/danych w repo. |
| `CLOUDSCENE` | Cloudscene: komercyjna platforma katalogu DC/IXP/fiber; brak otwartej licencji | Umowa API/licencja; `https://cloudscene.com/`. | `pending+disabled` | `true` | Outreach/umowa → po licencji offline import eksportu; brak scrapingu/danych w repo. |
| `DATACENTERS_COM` | Datacenters.com: komercyjne zbiory/płatne pobrania; brak otwartej licencji | Umowa/licencja; `https://www.datacenters.com/`. | `pending+disabled` | `true` | Outreach/umowa → po licencji offline import eksportu; brak scrapingu/danych w repo. |
| `FIBERLOCATOR` | FiberLocator: komercyjna mapa fiber, subskrypcja/umowa | Umowa/API; `https://www.fiberlocator.com/`. | `pending+disabled` | `true` | Outreach/umowa → po licencji offline import eksportu; brak scrapingu/danych w repo. |
| `LIGHTSOURCE` | LightSource: komercyjny katalog budynków/tras światłowodowych | Umowa/API; `https://www.lightsource.com/`. | `pending+disabled` | `true` | Outreach/umowa → po licencji offline import eksportu; brak scrapingu/danych w repo. |
| `VETRO_FIBERMAP` | VETRO FiberMap: komercyjne FiberMap/API, brak otwartej licencji | Umowa/API; `https://www.vetrofibermap.com/`. | `pending+disabled` | `true` | Outreach/umowa → po licencji offline import eksportu; brak scrapingu/danych w repo. |
| `CAIDA_AS_RANK` | CAIDA ASRank: ranking AS/org (customer cone); brak ruchu/przychodów | CAIDA Public-AUA/Master AUA: wyłącznie non-profit research/education, **zakaz dystrybucji/transferu poza instytucję**, cytowanie/raportowanie/expunge; AUA zależne od datasetu; `https://www.caida.org/about/legal/aua/`, `https://catalog.caida.org/dataset/as_rank`. | `pending+disabled` | `true` | Rejestracja/akceptacja AUA przez CAIDA (zapisz `consent_reference`/`consent_date`); po zgodzie tylko wewnętrzne wyniki badawcze, bez redystrybucji/API publicznego/raw; brak danych w repo. |
| `CAIDA_ITDK` | CAIDA ITDK: router-level traceroute; nowsze wersje restricted/na wniosek | Master AUA + wniosek o dostęp dla nowszych wersji; `https://catalog.caida.org/dataset/ark_itdk`. | `pending+disabled` | `true` | Wniosek o dostęp + AUA (zapisz dowód); tylko wewnętrzne badanie/historyczne, bez redystrybucji/raw; brak danych w repo. |
| `CLOUD_CDN_POPS` | AWS/Azure/GCP/Cloudflare PoP/Direct Connect/ExpressRoute — publiczne strony/statusy, brak otwartego bulk | Brak otwartej licencji na redystrybucję; ToS per dostawca; wymagana pisemna zgoda/outreach przez oficjalne kanały/contact/legal; obecność chmury pośrednio przez PeeringDB/OSM. | `pending+disabled` | `true` | Outreach do providerów; po zgodzie ręczne allowlistowane pola/manualny eksport; brak scrapingu/danych w repo. |
| `ITU_SNS` | ITU Space Network Systems filings/gatewaye (często płatne/ograniczone/TIES); bramy satelitarne Europy jako jawna luka | Brak potwierdzonej otwartej licencji; dostęp TIES/płatny/wniosek/umowa; `https://www.itu.int/`. | `pending+disabled` | `true` | Wniosek ITU/umowa → po zgodzie opcjonalny kontekst gateway z przeglądem wrażliwości/approximate; brak scrapingu/danych w repo. |
| `FACILITY_ENERGY_PUBLIC` | Jawne ujawnienia energii/PUE/WUE per obiekt od operatorów; brak jednego źródła/otwartej licencji | Licencja per ujawnienie/operator; wymagana weryfikacja/consent i provenance; kontekst EED `https://energy.ec.europa.eu/topics/energy-efficiency/energy-efficiency-targets-directive-and-rules/energy-efficiency-directive/energy-performance-data-centres_en`. | `pending+disabled` | `true` | Tylko jawne publiczne ujawnienia per obiekt po licencji/consent, z `source_url`/provenance; brak szacowania/scrapingu/danych w repo; `EU_EED_DC_REPORTING` tylko agregaty UE/państwa; [`network-facility-energy.md`](network-facility-energy.md). |

### Istniejące / planowane statusy (7: `OPENCELLID` sprzed 0063, 6 nowych warunkowych `pending+disabled` w 0063)

| Source key | Co daje / ograniczenie | Dostęp, URL, licencja, outreach | Seed/status | `consent_required` | Import / działanie |
| --- | --- | --- | --- | --- | --- |
| `OPENCELLID` | Crowdsourced obserwacje komórek (MCC 260); **estymowane lokalizacje**, jakość społecznościowa; nie regulator/5G | CC BY-SA 4.0; atrybucja/share-alike, API/downloads token `OPENCELLID_API_KEY`; `https://docs.opencellid.org/docs/attribution`; jakość „estimated, not confirmed tower sites”. | istniejący `approved+enabled` (0039) | `false` | Pozostaje opcjonalnym kontekstem komórkowym z notą jakościową/share-alike; **nie mieszać z UKE ani pokryciem**; worker `opencellid`, cache `opencellid:mcc:260`; bez scrapingu/nowych danych; brak danych pokrycia w repo. |
| `OPEN_FIBRE_DATA` | OFDS/otwarte dane krajowe; licencja per zbiór (np. Licence Ouverte, ODbL) | `https://standard.ofds.info/en/latest/`; licencja per wydawca — weryfikacja konkretnego zbioru w PR; `consent_required=false`. | `pending+disabled` (0063) | `false` | `network-route-import --dry-run` do walidacji; zapis dopiero po `approved` i weryfikacji licencji/atrybucji zbioru w PR; bez danych w repo; [`network-routes.md`](network-routes.md). |
| `RIPE_RIS` | RIPE RIS — logiczne BGP/routing (MRT); research/network operation, brak redystrybucji/re-pakowania bez zgody | RIPE Data Repository T&C: `https://www.ripe.net/about-us/legal/ripe-data-repository-terms-and-conditions`; konto/T&C RIPE NCC; atrybucja/informowanie NCC. | `pending+disabled` (0063) | `false` | Po akceptacji T&C/konta tylko lokalne/offline badania/agregaty, bez publicznego bulk/redystrybucji; RouteViews pozostaje rdzeniem; brak danych w repo; [`network-routing.md`](network-routing.md). |
| `RIPESTAT` | RIPEstat — logiczne BGP/routing/prefixy; research/analiza dozwolone, zakaz re-pakowania/redystrybucji | RIPEstat T&C: `https://www.ripe.net/about-us/legal/ripestat-service-terms-and-conditions`; przy publikacji badań e-mail **`stat@ripe.net`** + atrybucja; komercja tylko pisemnie. | `pending+disabled` (0063) | `false` | Po rejestracji/limicie (sourceapp) tylko lokalne/offline zapytania i agregaty badawcze; bez publicznego bulk/redystrybucji; brak danych w repo. |
| `EU_EED_DC_REPORTING` | EED Article 12 / Delegated Regulation (EU) 2024/1364 — **tylko agregaty UE/państwa**; dane per-facility poufne | Brak zweryfikowanego otwartego API/licencji na ponowne użycie; ToU/outreach przez portal KE; `https://energy.ec.europa.eu/topics/energy-efficiency/energy-efficiency-targets-directive-and-rules/energy-efficiency-directive/energy-performance-data-centres_en`. | `pending+disabled` (0063) | `false` | Po weryfikacji ToU/outreach tylko agregaty kraj/UE; brak per-facility/realnych danych w repo; [`network-facility-energy.md`](network-facility-energy.md). |
| `IODA` | IODA (Georgia Tech) — sygnały awarii; **brak formalnej licencji**, copyright Georgia Tech Research Corporation | Wymagana **pisemna zgoda**; API `https://api.ioda.inetintel.cc.gatech.edu/v2/`, portal `https://ioda.inetintel.cc.gatech.edu/`; brak scrapingu. | `pending+disabled` (0063) | `true` | Pisemna zgoda + `consent_reference`/`consent_date`; tylko agregaty kraj/ASN; brak danych/importów w repo; [`network-outages.md`](network-outages.md). |
| `IXP_TRAFFIC_OPTIONAL` | Statystyki ruchu IXP (DE-CIX/AMS-IX/LINX itd.) — customer-scoped/IX-API, umowa per IXP | Umowa/klucz per IXP; `https://www.ix-api.net/`; brak publicznego otwartego API statystyk. | `pending+disabled` (0063) | `true` | Umowa/pisemna zgoda + `consent_reference`/`consent_date`; import tylko zagregowanych pomiarów przez `network-ixp-traffic-import`; bez danych klientów/IP/raw; [`network-outages.md`](network-outages.md). |

### Bez seedu — informacyjne / comparison-only

| Wpis | Co daje / ograniczenie | Warunki | Działanie |
| --- | --- | --- | --- |
| OpenInfraMap | Wizualizacja OSM/infrastruktury | OSM ODbL (istniejący `OSM`); brak własnych praw do kafelków; nie scrapować kafelków. | Tylko wizualizacja/referencja; import przez istniejący OSM/Geofabrik/CLI po allowliście tagów; brak danych w repo. |
| OpenGridWorks / PeeringDB viz | Wizualizacje/informacyjne | Brak własnych praw; PeeringDB AUP przez istniejący `PEERINGDB`. | Tylko odniesienie informacyjne, bez scrapingu/danych w repo. |
| Kopie/scrapy GitHub/Kaggle | Skopiowane/opracowane zbiory (TeleGeography NC-SA, „world cities”) | Pochodne licencje/niepewne, nieaktualne. | **Brak seedu — `rejected as primary`**; wyłącznie comparison-only po weryfikacji pierwotnej licencji i pochodzenia; nie źródło danych/importu. |

## Źródła Wave 7 `approved+enabled` (poza macierzą przywróconych)

Te istniejące/nowe źródła są zatwierdzone i włączone w migracji `0063` (lub
istnieją z Wave 6) i nie wymagają outreachu; polityka i warunki są w
runbookach domenowych: `OSM` (ODbL, `osm-network-routes`), `EMODNET_HA` (CC BY
4.0, `emodnet-ha-cables`), `WIKIDATA` (CC0), `WORLD_BANK_BANDWIDTH` (CC BY
4.0, `worldbank-bandwidth`), `MLAB_NDT`/`OOKLA_OPEN` (CC0 1.0 / CC BY-NC-SA
4.0, offline CLI), `HELCOM_CABLES` (CC-BY, Baltic), `PCH_IXP_DIRECTORY` (CC
BY-NC-SA 3.0 dane / 4.0 strona, offline CLI), **`ITU_DATAHUB_BANDWIDTH`**
(CC BY-NC-SA 3.0 IGO, ITU DataHub serie 242/451, niekomercyjnie/badawczo,
offline CLI; worker `worldbank-bandwidth` wycofany w 0069), **`OONI`** (CC BY-NC-SA 4.0,
zagregowany `ANOMALY_INDEX`, `network-ooni-import`), `RTR_BROADBAND_ATLAS`
(CC BY 3.0 AT), `ANACOM_COVERAGE` (CC BY 4.0), `WRI_POWER_PLANTS` (CC BY 4.0,
v1.3.0 2021), `ROUTEVIEWS` (CC BY 4.0, `network-routing-import`),
`CLOUDFLARE_RADAR` (CC BY-NC 4.0, token env, `cloudflare-radar`),
`ARCEP_COVERAGE` (Licence Ouverte), `OFCOM_CONNECTED_NATIONS` (OGL v3.0),
`WRI_AQUEDUCT`/`GLOBAL_SOLAR_ATLAS`/`GLOBAL_WIND_ATLAS` (CC BY 4.0) oraz z
Wave 6 `GEONAMES`, `GHSL_UCDB`, `EUROSTAT_GISCO`, `PEERINGDB` i istniejący
`OPENCELLID` (0039). Żadne z nich nie jest automatycznie rozszerzane o nowe
pola ani mieszane z UKE/pokryciem; warunki i atrybucje nie zmieniają się bez
PR. Pełne opisy: [`network-routes.md`](network-routes.md),
[`network-bandwidth.md`](network-bandwidth.md),
[`network-routing.md`](network-routing.md),
[`network-outages.md`](network-outages.md),
[`network-coverage.md`](network-coverage.md),
[`network-facility-energy.md`](network-facility-energy.md),
[`network-data.md`](network-data.md).

## Szablony outreachu

Adres e-mail odbiorcy ustal wyłącznie z oficjalnej strony/regulaminu źródła
(np. sekcja Contact/Legal/Data policy podanej w macierzy). Nie zgaduj
adresów ani nie używaj kont prywatnych. Znany publiczny adres z T&C to
`stat@ripe.net` (powiadomienie o publikacji badań RIPEstat).

**Szablon e-maila (EN):**

```text
Subject: Research / non-commercial data access request — <SOURCE_KEY> (<official source name>)

Hello,

I am working on a private, non-commercial research platform that maps European
telecommunications infrastructure. We would like to ask about access to
<dataset/product> for non-commercial research use.

Requested data: <minimal allowlisted fields>
Intended use: private/internal non-commercial analysis and map presentation
(no resale, no bulk redistribution, no scraping, no public raw dump)
Attribution proposed: <exact attribution>
Retention/derived data: <retention and derived outputs>
Licence/terms: <link to licence/ToS/AUP we reviewed>

Could you confirm whether a research/non-commercial licence or written
permission is available, the permitted fields, retention, and display of
derived results? If a specific agreement or form is required, please send it.

Thank you,
<name/role>
<organization/project URL>
<reply contact>
```

**Szablon formularza / wniosku URL (EN):**

```text
I request non-commercial research access to <SOURCE_KEY> / <product> under
<licence or ToS URL>. Scope: Europe, non-commercial private research platform;
allowlisted public business fields only (<fields>); no raw data, no personal
data, no contacts, no scraping, no bulk redistribution; attribution:
<attribution>; retention: <period>; derived outputs: <allowed maps/aggregates>.
Please confirm the applicable licence/agreement and any registration or
attestation required before use.
```

**Outcome i luki (stan 2026-12-18):** żadne z 39 przywróconych źródeł nie
zostało włączone; brak danych/workerów/importów/zależności w repo i bazie.
Otwarte luki: brak potwierdzonej warstwy kabli w OSPAR/ICES/UNEP-MAP; GEM ma
mieszaną licencję (`TZ ID` = CC BY-NC 4.0) i formularze pobrań; FCC jest
US-only; ENTSO-E tylko free-list; PCH wymaga weryfikacji jednostki/okresu
(patrz [`network-outages.md`](network-outages.md)); RIPE/RPKI/CAIDA/IODA/
ISOC/IXP/cloud PoP/ITU/katalogi komercyjne wymagają zgody, umowy, konta lub
outreachu; brak europejskiej listy bram satelitarnych; `IT_AGCOM_COVERAGE`
to backlog kolejnej paczki pokrycia.

## Procedura włączenia źródła (enable)

1. **Weryfikacja licencji/ToS/rejestracji.** Przeczytaj aktualny regulamin
   i metadane konkretnego zbioru; zapisz link do wersji licencji/ToS, datę
   weryfikacji i zakres pól w tickecie/PR. Dla `approved+disabled` sprawdź,
   czy licencja nadal obowiązuje i czy metadata nie wskazują wyjątków
   (np. restricted/third-party/TZ).
2. **Zgoda pisemna, jeśli `consent_required=true`.** Uzyskaj umowę/AUA/
   pisemną zgodę przez oficjalny kanał (szablon wyżej). Zapisz wewnętrznie:
   - `consent_reference` — 1–500 znaków opisujących dokument/link/umowę,
   - `consent_date` — data `YYYY-MM-DD`.
   Pola te nigdy nie trafiają do API/MVT/UI/eksportu ani logów.
3. **PR z aktualizacją katalogu.** Dodaj nową migrację (nie edytuj wdrożonej
   `0063` na produkcji) z `UPDATE source_catalog` ustawiającym:
   `license_status='approved'`, `enabled=true` (dopiero po pełnej
   weryfikacji), zaktualizowane `license`/`attribution`/`terms_url`/
   `privacy_review`, a dla `consent_required=true` również
   `consent_reference`/`consent_date`. Zachowaj `category='NETWORK_INFRA'`.
   Dla źródeł tylko-kontekstowych rozważ pozostawienie `enabled=false` do
   czasu dodania adaptera/CLI. Zaktualizuj testy schema/constraints i, jeśli
   zmieniasz liczbę statusów, `scripts/check-schema.sql`.
4. **Adapter/import tylko w PR.** Dodaj wyłącznie allowlistowane pola,
   odrzucaj `raw`/kontakty/adresy/IP/postcode/komórki rastra/geometrie
   kafelków, stosuj bramkę źródła (w tym consent), `--dry-run`, transakcję,
   soft-delete tylko własnego źródła i audyt `network_import_runs`. Jeśli
   źródło wymaga HTTP, przejdź politykę [`worker-http-cache.md`](worker-http-cache.md)
   i allowlistę `scripts/tests/check-worker-cache-policy.sh`.
5. **Testy wyłącznie syntetyczne.** Fixture nie może zawierać rzeczywistych
   rekordów przywróconego źródła. Dodaj testy: pending/disabled/brak zgody
   blokują zapis i HTTP (`source gate blocked: <KEY>`); approved+enabled+
   consent przechodzi; brak `raw`/PII w DB/API/MVT/UI/eksporcie; gating
   publicznych endpointów i MVT; brak zmian w `network_sites`/`stations`/
   `external_sites`.
6. **Dokumentacja i deploy.** Zaktualizuj macierz powyżej, `README.md`,
   `source-onboarding.md`, runbook domenowy, `About`/atrybucje i
   `deploy/coolify.md` (tylko jeśli powstaje worker-app; offline CLI nie
   wymaga aplikacji). Uruchom `--dry-run`, następnie owner-import/worker
   zgodnie z runbookiem; zweryfikuj `source_freshness`, bramkę i atrybucję.
7. **Zakazy.** Nie scraping, nie omijanie rejestracji/płatności/ToS, nie
   obchodzenie limitów/API, nie kopiowanie danych do repo/testów/DB bez
   zgody, nie mieszanie z UKE/pokryciem/PeeringDB declared capacity.

## Weryfikacja

```bash
./scripts/check-source-catalog.sh
./scripts/tests/test-source-catalog-gate.sh
./scripts/tests/check-worker-cache-policy.sh --self-test
./scripts/tests/check-worker-cache-policy.sh
psql "$OWNER_DATABASE_URL" -v ON_ERROR_STOP=1 -f scripts/check-schema.sql
psql "$OWNER_DATABASE_URL" -v ON_ERROR_STOP=1 -f scripts/check-constraints.sql
```

Powiązane runbooki: [`network-data.md`](network-data.md),
[`network-routing.md`](network-routing.md), [`network-outages.md`](network-outages.md),
[`network-coverage.md`](network-coverage.md), [`network-facility-energy.md`](network-facility-energy.md),
[`network-routes.md`](network-routes.md), [`network-bandwidth.md`](network-bandwidth.md),
[`network-history.md`](network-history.md), [`network-admin.md`](network-admin.md),
[`source-onboarding.md`](source-onboarding.md).
