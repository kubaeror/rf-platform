export interface GlossaryTerm {
  id: string
  term: string
  definition: string
  aliases?: readonly string[]
}

/**
 * Polish glossary of the RF and data terms used by the application. Keep
 * entries plain text (no HTML) and aligned with the terminology in the tools,
 * LOS analysis, BTS catalog, map layers, and watchdogs.
 */
export const GLOSSARY_TERMS: readonly GlossaryTerm[] = [
  {
    id: 'erp-eirp',
    term: 'ERP / EIRP',
    aliases: ['efektywna moc promieniowana', 'moc promieniowania', 'moc nadawcy'],
    definition:
      'ERP (moc promieniowana efektywnie) określa moc nadajnika względem dipola półfalowego i jest wyrażana w dBW. EIRP (równoważna moc promieniowania izotropowego) odnosi się do idealnego źródła izotropowego i jest wyrażana w dBm. Przeliczenie: EIRP [dBm] = ERP [dBW] + 32,15 dB (30 dB różnicy jednostek i 2,15 dB zysku dipola).',
  },
  {
    id: 'dbm-dbw',
    term: 'dBm / dBW',
    aliases: ['decybel', 'moc', 'jednostki mocy'],
    definition:
      'Logarytmiczne jednostki mocy odniesione do 1 mW (dBm) i 1 W (dBW). 0 dBm to 1 mW, a 0 dBW to 1 W, czyli 30 dBm. Zmiana poziomu o 3 dB odpowiada w przybliżeniu dwukrotnemu wzrostowi lub spadkowi mocy. Zyski anten i straty toru radiowego podaje się w dB.',
  },
  {
    id: 'los-fresnel',
    term: 'LOS i strefa Fresnela',
    aliases: ['line of sight', 'widoczność', 'fresnel', 'propagacja'],
    definition:
      'LOS (line of sight) to bezpośrednia widoczność geometryczna między nadajnikiem a odbiornikiem. Strefa Fresnela to obszar wokół linii łączącej, w którym odbicia i ugięcia fali mają największy wpływ na odbiór. Analiza LOS w RF Platform uwzględnia krzywiznę Ziemi i promień strefy Fresnela, ale bez modelu terenu i zabudowy — wynik opisuje widoczność geometryczną, a nie rzeczywistą propagację.',
  },
  {
    id: 'maidenhead',
    term: 'Lokator Maidenhead',
    aliases: ['maidenhead', 'lokator', 'siatka', 'grid'],
    definition:
      'System kodowania położenia geograficznego używany w służbie amatorskiej. Ziemię dzieli się na pola, kwadraty i podkwadraty; kolejne pary znaków zwiększają precyzję (2, 4 lub 6 znaków, np. KO02mf). Narzędzia i siatka mapy przeliczają lokator na współrzędne i odwrotnie.',
  },
  {
    id: 'teryt',
    term: 'TERYT',
    aliases: ['region', 'województwo', 'powiat', 'kod terytorialny'],
    definition:
      'Krajowy Rejestr Urzędowy Podziału Terytorialnego Kraju prowadzony przez GUS. W danych platformy kod TERYT identyfikuje województwo (2 cyfry), powiat (4 cyfry) lub jednostkę niższego szczebla (do 7 cyfr); filtry TERYT dotyczą stacji i kanałów UKE, a watchdogi mogą po nim filtrować.',
  },
  {
    id: 'bts',
    term: 'BTS',
    aliases: ['stacja bazowa', 'opencellid', 'uke', 'bts'],
    definition:
      'Base Transceiver Station — stacja bazowa sieci komórkowej. Katalog BTS w RF Platform łączy pozwolenia UKE z obserwacjami OpenCelliD i przypisuje im stany dopasowania (połączone, tylko UKE, tylko OpenCelliD, wymaga weryfikacji); pozycje z OpenCelliD są szacunkowe.',
  },
  {
    id: '5g-nr',
    term: '5G NR',
    aliases: ['5g', 'nr', 'mimo', 'lte', 'sieć komórkowa'],
    definition:
      'New Radio — standard radiowy sieci komórkowych piątej generacji, oznaczany w katalogu BTS jako typ sieci NR. Występuje obok technologii GSM, UMTS i LTE w danych UKE oraz OpenCelliD. Standard 5G NR wykorzystuje m.in. technikę MIMO (wiele anten nadawczych i odbiorczych); platforma nie przechowuje osobnego atrybutu MIMO, tylko typ sieci NR.',
  },
  {
    id: 'sgp4-tle',
    term: 'SGP4 i TLE',
    aliases: ['satelita', 'orbita', 'przelot', 'tle', 'sgp4'],
    definition:
      'TLE (Two-Line Element) to zestaw elementów orbitalnych satelity, a SGP4 to model propagacji wyznaczający jego pozycję na podstawie TLE. Pozycje satelitów i przeloty w platformie to predykcje obliczone z TLE, a nie dane pomiarowe; wiek TLE informuje o aktualności danych.',
  },
]

/**
 * Fold Polish text for case-insensitive and diacritic-insensitive matching.
 * NFD decomposes most accented letters; `ł` is handled explicitly because it
 * does not have a canonical decomposition.
 */
function foldText(value: string): string {
  return value
    .toLocaleLowerCase('pl')
    .normalize('NFD')
    .replace(/[\u0300-\u036f]/g, '')
    .replace(/ł/g, 'l')
}

/** Search glossary terms by name, aliases, and definition. */
export function searchGlossary(query: string): GlossaryTerm[] {
  const normalizedQuery = foldText(query.trim().replace(/\s+/g, ' '))

  if (!normalizedQuery) {
    return [...GLOSSARY_TERMS]
  }

  const tokens = normalizedQuery.split(' ')

  return GLOSSARY_TERMS.filter((entry) => {
    const haystack = foldText(
      [entry.term, ...(entry.aliases ?? []), entry.definition].join(' '),
    )
    return tokens.every((token) => haystack.includes(token))
  })
}
