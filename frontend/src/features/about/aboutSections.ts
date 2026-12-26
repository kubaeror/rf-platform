import { isKnownLabel, labelOf } from '@/lib/labels'
import type { DataSourceInfo } from '@/types/api'

export type AboutSectionId = 'o-platformie' | 'zrodla' | 'metodologia' | 'rodo'

export const ABOUT_SECTION_QUERY_PARAM = 'sekcja'
export const DEFAULT_ABOUT_SECTION_ID: AboutSectionId = 'o-platformie'

export const ABOUT_SECTIONS: readonly {
  id: AboutSectionId
  label: string
}[] = [
  { id: 'o-platformie', label: 'O platformie' },
  { id: 'zrodla', label: 'Źródła i licencje' },
  { id: 'metodologia', label: 'Metodologia' },
  { id: 'rodo', label: 'RODO i prywatność' },
]

const SECTION_IDS = new Set<string>(ABOUT_SECTIONS.map((section) => section.id))

/** Parses a `?sekcja=` value, falling back to the overview tab. */
export function parseAboutSection(
  value: string | null | undefined,
): AboutSectionId {
  const trimmed = value?.trim().toLowerCase()
  if (trimmed && SECTION_IDS.has(trimmed)) {
    return trimmed as AboutSectionId
  }

  return DEFAULT_ABOUT_SECTION_ID
}

export const ABOUT_OVERVIEW = {
  paragraphs: [
    'RF Platform to prywatna, samodzielnie hostowana platforma do przeglądania polskich danych o widmie i infrastrukturze radiowej: rejestrów UKE, stacji bazowych BTS, łączy radiolinkowych, radiofonii, służby amatorskiej, danych morskich i lotniczych oraz feedów na żywo.',
    'Celem jest zebranie rozproszonych rejestrów w jednym miejscu i pokazanie ich na mapie wraz z pełną atrybucją i informacją o pochodzeniu. Platforma działa prywatnie: nie ma publicznej rejestracji, publicznego eksportu danych ani zewnętrznej analityki.',
    'Architektura: backend w Rust (Axum, PostgreSQL + PostGIS, Redis), frontend React z MapLibre GL oraz oddzielne workery pobierające dane źródłowe. Dane bieżące i migawki historyczne są rozdzielone, a warstwy pochodne mają jawne oznaczenia.',
  ],
  privacyNotes: [
    'Brak publicznej rejestracji — konta zakłada administrator.',
    'Brak analityki zewnętrznej i śledzenia użytkowników.',
  ],
  shortcuts: [
    {
      to: '/map',
      label: 'Mapa',
      description: 'Warstwy stacji, sieci i danych na żywo.',
    },
    {
      to: '/bts',
      label: 'BTS — stacje bazowe',
      description: 'Katalog stacji bazowych UKE i OpenCelliD.',
    },
    {
      to: '/tools',
      label: 'Narzędzia RF',
      description: 'Lokatory, współrzędne, budżet łącza i pomiary.',
    },
  ],
} as const

export const DATA_REFERENCE_BANNER = 'Dane referencyjne — nie do nawigacji'

export const DATA_REFERENCE_NOTICES = [
  {
    id: 'maritime',
    scope: 'Dane morskie',
    body: 'Warstwy SIPAM i EMODnet (batymetria, siedliska, aktywność człowieka) służą wyłącznie do celów informacyjnych i poglądowych.',
  },
  {
    id: 'aviation',
    scope: 'Dane lotnicze',
    body: 'Lotniska, navaidy i przestrzenie powietrzne pochodzą z OurAirports i nie są przeznaczone do nawigacji ani planowania lotu.',
  },
] as const

export const ATTRIBUTION_ANNEX = {
  title: 'Aneks atrybucji: dane morskie i lotnicze',
  items: [
    'EMODnet Bathymetry: EMODnet Bathymetry Consortium (2024). EMODnet Digital Bathymetry (DTM 2024). CC BY 4.0. Not for navigation.',
    'EMODnet Seabed Habitats: Licensed under CC-BY 4.0 from the European Marine Observation and Data Network (EMODnet) Seabed Habitats initiative. Modelowane, nie surveyowe.',
    'EMODnet Human Activities: This data was downloaded from the EMODnet Portal (https://emodnet.ec.europa.eu/en/). CC BY 4.0.',
    'SIPAM: Źródło: SIPAM – System Informacji Przestrzennej Administracji Morskiej (CC BY 3.0 PL).',
    'OurAirports: Public Domain — atrybucja OurAirports (https://ourairports.com); dane referencyjne, nie do nawigacji.',
  ],
  externalLinksTo: '/open-data/external',
  externalLinksLabel: 'Zobacz pełną listę linków zewnętrznych',
} as const

export const NETWORK_ATTRIBUTION_ANNEX = {
  title: 'Aneks atrybucji: warstwa sieciowa (Wave 6)',
  items: [
    'GeoNames · CC BY 4.0 — © GeoNames (https://www.geonames.org/); miasta Europy (cities15000), dane publiczne.',
    'GHSL Urban Centre Database R2024A · CC BY 4.0 — © European Union, Joint Research Centre — GHSL Urban Centre Database R2024A (CC BY 4.0).',
    'OpenStreetMap contributors · ODbL 1.0 — © OpenStreetMap contributors (https://www.openstreetmap.org/copyright); obiekty building=data_center/data_centre i granice.',
    'Eurostat/GISCO · © EuroGeographics for the administrative boundaries — Eurostat/GISCO, użycie niekomercyjne/badawcze (zaakceptowane 2026-12-18); dane granic administracyjnych.',
    'PeeringDB · Acceptable Use Policy: użycie badawcze/niekomercyjne, bez bulk pass-on — atrybucja PeeringDB (https://www.peeringdb.com/aup).',
    'Wikidata · CC0 1.0 — opcjonalne metadane miast (bez osób fizycznych, kontaktów i notatek).',
    'Deklarowana pojemność portów IXP (PeeringDB / PCH IXP Directory, samodzielnie zgłaszana) — nie jest zmierzonym ruchem ani pojemnością tras backbone.',
    'OpenCelliD · CC BY-SA 4.0 — istniejący opcjonalny kontekst komórkowy poza warstwą sieciową (bez mieszania z UKE/pokryciem).',
  ],
} as const

export const WAVE7_ATTRIBUTION_ANNEX = {
  title: 'Aneks atrybucji: warstwa łączności i backbone (Wave 7)',
  items: [
    'RouteViews · CC BY 4.0 — University of Oregon (https://www.routeviews.org/routeviews/); logiczne obserwacje BGP, import offline.',
    'Cloudflare Radar · CC BY-NC 4.0 — Cloudflare Radar (https://radar.cloudflare.com/); wyłącznie niekomercyjne/badawcze, próbka sieci Cloudflare (brak zdarzenia nie oznacza braku awarii).',
    'OONI · CC BY-NC-SA 4.0 — Open Observatory of Network Interference (https://ooni.org/); tylko zagregowane wskaźniki anomalii kraj/ASN, bez surowych pomiarów.',
    'PCH IXP Directory · CC BY-NC-SA 3.0 (dane API; strona 4.0) — PCH IXP Directory (https://www.pch.net/ixp/data); katalog i publiczne statystyki po weryfikacji jednostki, nie mieszać z PeeringDB.',
    'HELCOM HOLAS 3 · CC-BY — HELCOM HOLAS 3 Dataset (2023) — Submarine cables HOLAS 3, HELCOM MADS (https://helcom.fi/baltic-sea-trends/data/data-policy/); wyłącznie Baltic Sea 2016–2021.',
    'ARCEP · Licence Ouverte / Open Licence (Etalab) — ARCEP (https://www.data.gouv.fr/datasets/mon-reseau-mobile); tylko agregaty gmina/LAU.',
    'Ofcom Connected Nations · OGL v3.0 — © Ofcom — Connected Nations (https://www.ofcom.org.uk/about-ofcom/our-research/opendata); tylko pliki LAU/national, UK = ISO2 GB.',
    'RTR Breitbandatlas · CC BY 3.0 AT — © RTR-GmbH / Breitbandbüro (https://www.data.gv.at/breitbandatlas); agregaty LAU/gmina z rastra 100×100 m bez komórek rastra.',
    'ANACOM GEO.ANACOM · CC BY 4.0 — ANACOM, nowy zbiór z 2026-12-07 (https://dados.gov.pt/datasets/cobertura-da-rede-fixa-de-comunicacoes-eletronicas); tylko agregaty LAU/gmina, bez adresów.',
    'WRI Aqueduct 4.0 · CC BY 4.0 — Source: WRI Aqueduct 4.0 (World Resources Institute, CC BY 4.0); basenowy wskaźnik ryzyka wodnego.',
    'WRI Global Power Plant Database v1.3.0 (2021) · CC BY 4.0 — Global Energy Observatory, Google, KTH Royal Institute of Technology in Stockholm, Enipedia, World Resources Institute (2021); tylko kontekst odległości POWER_PLANT_PROXIMITY, nie gwarancja przyłącza/mocy.',
    'Global Solar Atlas 2.0 / Global Wind Atlas 4.0 · CC BY 4.0 — Solargis/World Bank Group/ESMAP oraz DTU Wind and Energy Systems/World Bank Group/ESMAP; offline próbki, bez pełnego rastra.',
    'World Bank Open Data / ITU · CC BY 4.0 — International Telecommunication Union (ITU) via World Bank Open Data (CC BY 4.0); wskaźniki IT.NET.BNDW (Mbps) i IT.NET.BNDW.PC (bps/użytkownika), wyłącznie archiwalny import offline (WDI Database Archives).',
    'ITU DataHub · CC BY-NC-SA 3.0 IGO — International Telecommunication Union, ITU DataHub (https://datahub.itu.int/); serie 242/451 (Mbit/s, bit/s per inhabitant), 1991–2025, wyłącznie niekomercyjnie/badawczo z atrybucją i share-alike; import offline.',
    'M-Lab NDT · CC0 1.0 — The M-Lab NDT (Network Diagnostic Tool) Dataset (https://measurementlab.net/data/ndt/); offline zagregowane próbki ≥100, bez IP/UUID.',
    'Ookla Open Data · CC BY-NC-SA 4.0 — Speedtest by Ookla Global Fixed and Mobile Network Performance Map Tiles (https://github.com/teamookla/ookla-open-data); tylko niekomercyjnie z atrybucją i share-alike, offline agregaty bez geometrii kafelków.',
    'EMODnet Human Activities · CC BY 4.0 — This data was downloaded from the EMODnet Portal (https://emodnet.ec.europa.eu/en/), originator per layer; kable i istniejące warstwy morskie.',
    'OpenStreetMap · ODbL 1.0 — © OpenStreetMap contributors; trasy/kable/landingi tylko z allowlisty tagów, bez contact:* i osób.',
    'Wikidata · CC0 1.0 — opcjonalne metadane tras/landingów, bez osób i kontaktów.',
    'PeeringDB · AUP — użycie badawcze/niekomercyjne, bez bulk pass-on; deklarowana pojemność portów IXP (PeeringDB / PCH IXP Directory) jest self-reported, nie zmierzonym ruchem/backbone.',
    'OPENCELLID · CC BY-SA 4.0 — istniejący approved+enabled opcjonalny kontekst komórkowy z notą jakościową/share-alike (crowdsourced/estymowane lokalizacje); nie regulator/5G, nie mieszać z UKE/pokryciem.',
    'Przywrócone źródła badawcze (m.in. IT AGCOM CC BY 4.0, OSPAR ODIMS CC0/OAP CC BY 4.0, ICES CC BY 4.0, UNEP-MAP Decision IG.25/10, Global Energy Monitor CC BY 4.0 + rekordy TZ CC BY-NC 4.0, FCC public domain USA, GreenCalculus CC BY 4.0, EDF DC benchmarks Licence Ouverte 2.0, ENTSO-E free-list CC BY 4.0, Marine Regions CC BY 4.0, Natural Earth public domain) — wszystkie jako seedy disabled/pending, bez danych, workerów i importów.',
  ],
} as const

export const ABOUT_METHODOLOGY: readonly {
  id: string
  title: string
  body: string
}[] = [
  {
    id: 'time-travel',
    title: 'Podróż w czasie (as_of)',
    body: 'Parametr odczytuje zapisane migawki z konkretnej daty, a nie dane na żywo. Wyniki historyczne nie są mieszane z bieżącym stanem rejestrów.',
  },
  {
    id: 'estimated',
    title: 'Pozycje szacowane',
    body: 'Pozycje komórek z OpenCelliD są szacunkami społecznościowymi, a nie dokładnymi współrzędnymi masztu. Interfejs oznacza je jako szacowane i nie pozwala na ich mylenie z danymi z pozwoleń UKE.',
  },
  {
    id: 'bts-derived',
    title: 'BTS jako warstwa pochodna',
    body: 'Katalog BTS powstaje z połączenia pozwoleń UKE i obserwacji OpenCelliD. Dopasowanie ma jawne stany (połączone, tylko UKE, tylko OpenCelliD, wymaga weryfikacji), a atrybucja pochodzi od członków warstwy.',
  },
  {
    id: 'satellites',
    title: 'Pozycje satelitów (SGP4)',
    body: 'Pozycje satelitów są predykcjami orbitalnymi obliczanymi na podstawie TLE, a nie efemerydami. Mają oznaczenie wieku TLE i nie są danymi pomiarowymi.',
  },
  {
    id: 'los',
    title: 'LOS geometryczny bez terenu',
    body: 'Analiza LOS używa geometrii Ziemi i strefy Fresnela bez modelu terenu i zabudowy. Wynik opisuje widoczność geometryczną, a nie rzeczywistą propagację w terenie.',
  },
  {
    id: 'audibility',
    title: 'Słyszalność wg progów',
    body: 'Klasa słyszalności wynika z porównania mocy odbioru z czułością: sygnał na poziomie czułości lub wyższy jest w zasięgu, do 6 dB poniżej czułości pozostaje na granicy zasięgu, a poniżej tego progu jest poza zasięgiem.',
  },
  {
    id: 'network-bgp',
    title: 'Logiczna topologia BGP ≠ fizyczna trasa',
    body: 'ASN, prefiksy, peering i obserwacje RouteViews opisują logiczną topologię BGP (obecność ASN w mieście, relacje, prefiksy), a nie fizyczny przebieg kabla ani pojemność łącza. Warstwa routingu jest jawnie logiczna, `rpki_status` pozostaje domyślnie UNKNOWN, a API/MVT nie zwracają `peer_ip`, `next_hop` ani `raw`.',
  },
  {
    id: 'network-outages',
    title: 'Awarie i jakość — próbka i zagregowane anomalie',
    body: 'Cloudflare Radar to próbka sieci Cloudflare (CC BY-NC 4.0), a nie pełny obraz Internetu — brak zdarzenia nie oznacza braku awarii. OONI dostarcza wyłącznie zagregowany ANOMALY_INDEX kraj/ASN (CC BY-NC-SA 4.0, ≥100 próbek), bez surowych pomiarów, IP, URL-i i identyfikatorów probe; zagregowana anomalia nie jest potwierdzoną awarią. PCH IXP Directory publikuje katalog/publiczne statystyki offline po weryfikacji jednostki i okresu, nigdy jako deklarowana pojemność PeeringDB.',
  },
  {
    id: 'network-bandwidth',
    title: 'Cztery rozdzielone pojęcia przepustowości',
    body: 'Deklarowana pojemność portów IXP (PeeringDB / PCH IXP Directory, self-reported), krajowa przepustowość ITU/World Bank (roczna), zmierzona wydajność last-mile (M-Lab CC0, Ookla CC BY-NC-SA 4.0, ≥100 próbek) i deklarowana przepustowość tras (capacity_gbps/fiber_pairs tylko z pól źródłowych) to osobne metryki — nie mieszamy ich, nie sumujemy ani nie uzupełniamy brakujących. Brak danych pokazujemy jako „Brak danych”, nigdy nie fabrykujemy długości, pojemności, opóźnień ani lokalizacji.',
  },
  {
    id: 'network-geometry',
    title: 'Geometria przybliżona, luki i brak fabrykowania',
    body: 'Trasy ze źródłową geometrią (SOURCE_GEOMETRY/SIMPLIFIED_GEOMETRY) są oznaczone jako dokładne źródłowo; połączenia miasto–miasto bez geometrii (STRAIGHT_APPROX/CURVED_APPROX) mają is_approximate=true, linię przerywaną i notę „Trasa przybliżona — połączenie miasto–miasto, nie dokładny przebieg kabla.”. Luki pokrycia i brakujące pola pozostają NULL/„Brak danych” — nie są uzupełniane szacunkiem ani geokodowaniem; źródła warunkowe/pending nie renderują danych.',
  },
  {
    id: 'network-sensitivity',
    title: 'Wrażliwość infrastruktury krytycznej i kuracya',
    body: 'Nie publikujemy prywatnych ani niepublicznych dokładnych lokalizacji infrastruktury krytycznej. Reguły SUPPRESS ukrywają obiekt, APPROXIMATE usuwają dokładne współrzędne/geometrię z JSON/MVT/eksportu (i wykluczają z bbox), MERGE scala duplikaty single-hop z fan-inem, a DISMISS_CONFLICT zdejmuje kandydata; powód i aktor są tylko w audycie admina i nigdy nie wyciekają publicznie. Bramy satelitarne/cloud wymagają przeglądu wrażliwości przed publikacją.',
  },
]

export const ABOUT_HELP = {
  helpLabel: 'Pomoc i słowniczek',
  helpDescription:
    'Skróty klawiszowe, słowniczek pojęć RF i skróty do najważniejszych stron.',
  changelogLabel: 'Co nowego',
  changelogTo: '/changelog',
} as const

export const ABOUT_RODO = {
  intro:
    'Platforma przestrzega RODO (GDPR) i ogranicza przetwarzanie danych do niezbędnego minimum.',
  items: [
    {
      id: 'minimization',
      title: 'Minimalizacja danych',
      body: 'Przetwarzamy wyłącznie dane potrzebne do działania platformy i nie gromadzimy zbędnych informacji.',
    },
    {
      id: 'club-records',
      title: 'Brak nazwisk i adresów z rekordów klubowych',
      body: 'Dane klubowe ograniczamy do znaku wywoławczego, miejscowości, publicznych współrzędnych klubu i parametrów technicznych.',
    },
    {
      id: 'optouts',
      title: 'Opt-outy sieci mesh i amatorów',
      body: 'Aktywne zgody na usunięcie są respektowane przy każdym zapisie danych; wycofanie żądania przywraca wpis.',
    },
    {
      id: 'community',
      title: 'Brak surowych zgłoszeń społecznościowych',
      body: 'Materiał źródłowy zgłoszeń nie jest udostępniany publicznie i jest usuwany na żądanie.',
    },
    {
      id: 'account',
      title: 'Dane konta tylko do uwierzytelniania',
      body: 'Tabele users i sessions ograniczamy do danych potrzebnych do logowania i zarządzania kontem; nie trafiają one do publicznych odpowiedzi.',
    },
    {
      id: 'cookies',
      title: 'Ciasteczka rf_session i rf_csrf',
      body: 'Logowanie ustawia tylko niezbędne ciasteczka sesji i ochrony CSRF. Nie używamy ciasteczek marketingowych ani śledzących.',
    },
    {
      id: 'analytics',
      title: 'Brak analityki zewnętrznej',
      body: 'Nie korzystamy z zewnętrznych narzędzi analitycznych, reklamowych ani trackerów.',
    },
    {
      id: 'local-cache',
      title: 'Lokalny cache danych referencyjnych',
      body: 'Przeglądarka może zapisywać w IndexedDB wyłącznie wybrane dane referencyjne i operacyjne (stacje, BTS, dane otwarte, live, propagację, pokrycie) na potrzeby pracy offline. Cache nie zawiera danych osobowych, konta, watchdogów, alertów ani danych administracyjnych i jest czyszczony przy wylogowaniu oraz ręcznie w panelu „Dane lokalne”.',
    },
    {
      id: 'cache-export',
      title: 'Eksport cache',
      body: 'Panel „Dane lokalne” umożliwia eksport zapisanego cache do pliku JSON (rf-cache-YYYYMMDD.json) oraz ręczne wyczyszczenie danych offline. Eksport zawiera wyłącznie lokalnie zapisane odpowiedzi API i można go usunąć w każdej chwili.',
    },
    {
      id: 'offline-map',
      title: 'Mapa offline niedostępna',
      body: 'Kafelki mapy nie są zapisywane offline. Regulamin OpenFreeMap wymaga m.in. unikalnego User-Agent aplikacji, którego przeglądarka nie pozwala ustawić; lokalny cache odpowiedzi API opisany wyżej pozostaje bez zmian.',
    },
    {
      id: 'preferences',
      title: 'Preferencje konta',
      body: 'Preferencje powiadomień, domyślnego widoku mapy i jednostek są zapisywane wyłącznie dla Twojego konta w tabeli user_preferences. Eksport i import ustawień (rf-settings-YYYYMMDD.json) obejmują tylko te pięć ustawień — bez identyfikatorów konta, haseł, tokenów ani innych danych wrażliwych.',
    },
    {
      id: 'request-log',
      title: 'Log zapytań API',
      body: 'Log zapytań API przechowuje wyłącznie metadane operacyjne: metodę, endpoint, zredagowane query (wartości wrażliwych kluczy są zastępowane przez [redacted]), status, czas odpowiedzi, nazwę użytkownika, adres IP i User-Agent. Nie zapisujemy ciał żądań ani odpowiedzi, ciasteczek, haseł ani sekretów. Wpisy przechowujemy 30 dni, a podgląd logu i jego eksport mają wyłącznie administratorzy (panel /admin/request-log).',
    },
    {
      id: 'network-data',
      title: 'Dane sieciowe (Warstwa sieciowa Europy — Wave 6)',
      body: 'Dane sieciowe (miasta, granice, obiekty, IXP, operatorzy) pochodzą wyłącznie z publicznych danych biznesowych i obiektowych: nazw, typów, lokalizacji, statusów, populacji i deklarowanych parametrów. Nie przechowujemy ani nie udostępniamy e-maili, telefonów, osób kontaktowych (POC), notatek, adresów, adresów IP ani surowych payloadów (raw). Źródła objęte są bramką katalogu: źródła wyłączone lub oczekujące na zgodę nigdy nie są wyświetlane, a zakres jest niekomercyjny/badawczy (PeeringDB AUP: badania/niekomercyjne, bez bulk pass-on). Deklarowana pojemność portów IXP (PeeringDB / PCH IXP Directory) jest samodzielnie zgłaszana — nie jest zmierzonym ruchem ani pojemnością tras backbone. Atrybucje: GeoNames (CC BY 4.0), GHSL UCDB (CC BY 4.0), OpenStreetMap (ODbL), © EuroGeographics for the administrative boundaries (Eurostat/GISCO, użycie niekomercyjne), PeeringDB (AUP, użycie badawcze/niekomercyjne), Wikidata (CC0).',
    },
    {
      id: 'network-data-wave7',
      title: 'Dane łączności, routingu, pokrycia i energii (Wave 7)',
      body: 'Warstwa łączności Wave 7 zapisuje wyłącznie allowlistowane dane biznesowe/agregaty: trasy, landingi i właściciele (nazwy firm, bez @), deklarowaną i zmierzoną przepustowość (kraje/miasta/okresy/mediany, ≥100 próbek), logiczne ASN/prefiksy/peering, zagregowane wskaźniki awarii/jakości, agregaty pokrycia LAU/gmina/kraj, kontekst energetyczny/wodny z provenance oraz bezpieczne snapshoty historii. Nie przechowujemy ani nie zwracamy adresów IP, peer_ip/next_hop, UUID, surowych pomiarów, identyfikatorów probe/measurement, adresów, postcode, geometrii kafelków, komórek rastra, kontaktów, osób ani raw. Zwracamy wyłącznie allowlistowane publiczne linki źródłowe, warunków i atrybucji (source_url, terms, attribution) przepuszczane przez safeExternalUrl — bez linków zawierających poświadczenia ani wewnętrznych URL-i — oraz opublikowane publiczne współrzędne z flagami location_precision/przybliżenia (miasta, obiekty, landingi, trasy); dokładne współrzędne i geometria obiektów APPROXIMATE i SUPPRESSED nie są zwracane. Źródła warunkowe (OPEN_FIBRE_DATA, RIPE_RIS, RIPESTAT, EU_EED_DC_REPORTING, IODA, IXP_TRAFFIC_OPTIONAL, ISOC_PULSE i in.) oraz przywrócone źródła badawcze pozostają jako seedy disabled/pending (approved+disabled lub pending+disabled) bez danych, workerów i importów; nie scrapingujemy, nie omijamy ToS/rejestracji i nie przełączamy licencji automatycznie. OPENCELLID pozostaje istniejącym approved+enabled opcjonalnym kontekstem komórkowym CC BY-SA 4.0 (crowdsourced/estymowane lokalizacje z notą jakościową/share-alike; nie regulator/5G, nie mieszać z UKE/pokryciem).',
    },
    {
      id: 'network-budget',
      title: 'Budżet frontendu podniesiony 2026-12-18',
      body: 'Budżety gzip wynoszą: entry JS ≤ 220 KB, map chunk + worker ≤ 700 KB, CSS ≤ 90 KB, fonts ≤ 60 KB, total JS + worker ≤ 1600 KB (wcześniej 180/500/60/60/1100 KB). Podwyżkę zatwierdzono jawnie 2026-12-18 dla nowych zakładek `/network` (trasy, landingi, łączność, przepustowość, ASN/routing, awarie, pokrycie, historia, ścieżki/odporność), lazy `/admin/network`, nowych warstw mapy i wykresów/SVG bez bibliotek chartów; MapLibre pozostaje tylko w lazy `/map`, a progi Lighthouse/axe/overflow są bez zmian.',
    },
  ],
} as const

export type DataSourceStatusKind = 'active' | 'disabled' | 'pending'

export interface DataSourceStatusDisplay {
  kind: DataSourceStatusKind
  label: string
  tone: 'success' | 'warning' | 'neutral'
}

/**
 * Public catalog status: pending approval wins over enablement so a disabled
 * pending source is clearly marked as awaiting consent.
 */
export function dataSourceStatus(
  source: Pick<DataSourceInfo, 'enabled' | 'license_status'>,
): DataSourceStatusDisplay {
  const licenseStatus = source.license_status.trim().toLowerCase()

  if (licenseStatus === 'pending') {
    return {
      kind: 'pending',
      label: 'Oczekuje na zgodę',
      tone: 'warning',
    }
  }

  if (source.enabled && licenseStatus === 'approved') {
    return { kind: 'active', label: 'Aktywne', tone: 'success' }
  }

  return { kind: 'disabled', label: 'Wyłączone', tone: 'neutral' }
}

export function dataSourceCategoryLabel(category: string): string {
  return isKnownLabel('sourceCategory', category)
    ? labelOf('sourceCategory', category)
    : category
}

export function dataSourceFreshnessLabel(freshness: string): string {
  return isKnownLabel('dataFreshness', freshness)
    ? labelOf('dataFreshness', freshness)
    : freshness
}
