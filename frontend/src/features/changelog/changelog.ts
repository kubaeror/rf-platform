export interface ChangelogLink {
  label: string
  to: string
}

export interface ChangelogEntry {
  id: string
  /** ISO date (`YYYY-MM-DD`). Entries are ordered newest first. */
  date: string
  title: string
  items: readonly string[]
  links?: readonly ChangelogLink[]
}

/**
 * Static Polish changelog shown at `/changelog`. It summarizes user-visible
 * capabilities without internal issue or PR numbers and only links to real
 * in-app routes.
 */
export const CHANGELOG_ENTRIES: readonly ChangelogEntry[] = [
  {
    id: 'help-shortcuts-glossary',
    date: '2026-12-18',
    title: 'Pomoc, skróty klawiszowe i słowniczek',
    items: [
      'Globalna pomoc otwierana klawiszem ? z paska aplikacji i mapy, z zakładkami skrótów klawiszowych, słowniczka i linków.',
      'Pełna lista działających skrótów globalnych i mapowych oraz zamykanie okien dialogowych i menu klawiszem Esc.',
      'Słowniczek pojęć RF z wyszukiwaniem: ERP/EIRP, dBm/dBW, LOS i strefa Fresnela, lokator Maidenhead, TERYT, BTS, 5G NR oraz SGP4/TLE.',
      'Nowa strona „Co nowego” z podsumowaniem zmian oraz skróty w menu użytkownika i w stopce strony „O platformie”.',
    ],
    links: [
      { label: 'O platformie', to: '/about' },
      { label: 'Narzędzia RF', to: '/tools' },
      { label: 'Mapa', to: '/map' },
    ],
  },
  {
    id: 'map-2',
    date: '2026-12-18',
    title: 'Mapa 2.0: klastry BTS, siatka Maidenhead i eksport PNG',
    items: [
      'Warstwy klastrów BTS dla niskich zoomów i heatmapy zagęszczenia stacji bazowych, domyślnie wyłączone.',
      'Siatka lokatorów Maidenhead (2, 4 lub 6 znaków) rysowana dla bieżącego okna mapy.',
      'Linki kontekstowe do zewnętrznych serwisów dla współrzędnych stacji, popupów mapy i pomiarów.',
      'Eksport mapy do pliku PNG z atrybucjami aktywnych warstw, skalą, strzałką północy i znacznikiem czasu.',
      'Karty mobilne BTS z pełnym zestawem pól i akcjami dostępnymi z klawiatury.',
    ],
    links: [
      { label: 'Mapa', to: '/map' },
      { label: 'BTS — stacje bazowe', to: '/bts' },
    ],
  },
  {
    id: 'notifications-satellites',
    date: '2026-12-17',
    title: 'Powiadomienia i przypomnienia o przelotach satelitów',
    items: [
      'Centrum powiadomień z dzwonkiem i licznikiem nieprzeczytanych, filtrami oraz oznaczaniem jako przeczytane lub ukryte.',
      'Preferencje powiadomień z przełącznikami toastów i dźwięku.',
      'Watchdogi satelitarne z minimalną elewacją i czasem przypomnienia przed przelotem.',
      'Eksport przelotów satelitów do kalendarza w formacie .ics.',
    ],
    links: [
      { label: 'Powiadomienia', to: '/notifications' },
      { label: 'Satelity', to: '/open-data/satellites' },
      { label: 'Watchdogi', to: '/watchdogs' },
    ],
  },
  {
    id: 'search-diacritics',
    date: '2026-12-17',
    title: 'Wyszukiwanie odporne na polskie znaki',
    items: [
      'Globalne wyszukiwanie normalizuje wielkość liter i polskie znaki diakrytyczne — np. „lodz” znajduje „Łódź”.',
      'Wyniki są sortowane według trafności: najpierw prefiksy nazw, potem podobieństwo i nazwa.',
      'Indeksy trigramowe przyspieszają wyszukiwanie stacji, BTS, operatorów, urządzeń, radiofonii i sieci amatorskich.',
    ],
    links: [{ label: 'Mapa', to: '/map' }],
  },
  {
    id: 'platform-foundations',
    date: '2026-12-14',
    title: 'Fundamenty platformy: mapa, dane i narzędzia',
    items: [
      'Interaktywna mapa z warstwami stacji, BTS, danych na żywo, propagacji oraz danych morskich i lotniczych.',
      'Katalogi BTS, danych otwartych UKE i GIOŚ, radiofonii DAB+/DVB-T, sieci amatorskich, satelitów i LoRaWAN.',
      'Narzędzia RF: lokator Maidenhead, współrzędne, budżet łącza, odległość i azymut oraz pomiary na mapie.',
      'Tryb historyczny (podróż w czasie), watchdogi z alertami, eksport danych, ulubione, zapisane widoki, lokalny cache i motywy.',
    ],
    links: [
      { label: 'Dane otwarte', to: '/open-data' },
      { label: 'Narzędzia RF', to: '/tools' },
      { label: 'O platformie', to: '/about' },
    ],
  },
]
