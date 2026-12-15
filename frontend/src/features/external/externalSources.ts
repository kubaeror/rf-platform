/**
 * Static external-link inventory for sources that are deliberately not
 * ingested. Nothing in this module performs a request; the page only opens the
 * original service in a new tab so the status and licence position stay
 * visible.
 */
export type ExternalSourceStatus =
  | 'pending'
  | 'deferred'
  | 'rejected'
  | 'manual'

export interface ExternalSource {
  name: string
  scope: string
  status: ExternalSourceStatus
  statusLabel: string
  description: string
  reason: string
  url: string
}

export const EXTERNAL_SOURCES: readonly ExternalSource[] = [
  {
    name: 'GPSJam',
    scope: 'GNSS / zakłócenia',
    status: 'pending',
    statusLabel: 'Oczekuje na zgodę',
    description:
      'Dzienna mapa komórek H3 z samolotów zgłaszających podejrzane warunki GNSS, obejmująca Polskę i Bałtyk.',
    reason:
      'Brak licencji na dane; wymagana zgoda autora i potwierdzenie warunków ADS-B Exchange / airplanes.live.',
    url: 'https://gpsjam.org',
  },
  {
    name: 'SOTA',
    scope: 'Programy outdoorowe',
    status: 'pending',
    statusLabel: 'Oczekuje na zgodę',
    description:
      'Summits on the Air: 211 szczytów w 15 regionach SP, z współrzędnymi i odniesieniami.',
    reason:
      'Prywatne API, brak zgody na komercyjne wykorzystanie i agregację; wymagany kontakt z SOTA MT.',
    url: 'https://www.sota.org.uk',
  },
  {
    name: 'POTA',
    scope: 'Programy outdoorowe',
    status: 'pending',
    statusLabel: 'Oczekuje na zgodę',
    description:
      'Parks on the Air: około 3 031 parków PL i szczegóły obszarów chronionych.',
    reason:
      'Brak oficjalnej licencji danych i stabilnego API; POTA nie udostępnia danych zewnętrznym serwisom bez zgody.',
    url: 'https://pota.app',
  },
  {
    name: 'IOTA',
    scope: 'Programy outdoorowe',
    status: 'pending',
    statusLabel: 'Oczekuje na zgodę',
    description:
      'Islands on the Air: grupy wysp, m.in. EU-132 i EU-129, oraz odniesienia programu.',
    reason:
      'Katalog dostępny wyłącznie do osobistego, niekomercyjnego użytku; wymagana zgoda RSGB/IOTA.',
    url: 'https://www.iota-world.org',
  },
  {
    name: 'HamQTH',
    scope: 'Callbook',
    status: 'pending',
    statusLabel: 'Oczekuje na zgodę',
    description:
      'Callbook amatorski z API; wymaga konta i klucza, a dane obejmują imię, adres i e-mail.',
    reason:
      'Polityka prywatności ogranicza odbiorców do zarejestrowanych radioamatorów; wymagana zgoda i minimalizacja pól.',
    url: 'https://www.hamqth.com',
  },
  {
    name: 'BeaconDB',
    scope: 'Community RF',
    status: 'deferred',
    statusLabel: 'Odroczone',
    description:
      'Otwarta baza obserwacji Wi-Fi, Bluetooth i stacji bazowych; publiczne zrzuty mają dopiero powstać.',
    reason:
      'Eksporty danych nie są jeszcze gotowe; dodatkowo dane Wi-Fi mogą ujawniać lokalizacje prywatne.',
    url: 'https://beacondb.net',
  },
  {
    name: 'PeeringDB',
    scope: 'Infrastruktura sieci',
    status: 'pending',
    statusLabel: 'Oczekuje na zgodę',
    description:
      'Katalog IXP i facility; w Polsce 17 IXP i 81 facility, część bez współrzędnych.',
    reason:
      'AUP wymaga uprzedniej zgody na reprodukcję i transmisję danych; obecnie tylko odnośnik zewnętrzny.',
    url: 'https://www.peeringdb.com',
  },
  {
    name: 'OpenAIP',
    scope: 'Lotnictwo',
    status: 'pending',
    statusLabel: 'Oczekuje na zgodę',
    description:
      'Dane lotnicze OpenAIP: przestrzenie powietrzne i lotniska, uzupełnienie OurAirports.',
    reason:
      'Licencja CC BY-NC 4.0 wymaga przeglądu prawnego; źródło pozostaje wyłączone.',
    url: 'https://www.openaip.net',
  },
  {
    name: 'IMGW',
    scope: 'Pogoda / hydrologia',
    status: 'deferred',
    statusLabel: 'Odroczone',
    description:
      'Dane meteorologiczne i hydrologiczne IMGW, uzupełnienie jakości powietrza.',
    reason:
      'Licencja CC BY-NC-ND wymaga przeglądu prawnego; brak ingestii do czasu decyzji.',
    url: 'https://danepubliczne.imgw.pl',
  },
  {
    name: 'WWFF',
    scope: 'Programy outdoorowe',
    status: 'rejected',
    statusLabel: 'Odrzucone',
    description:
      'World Wide Flora & Fauna: około 3 150 referencji SPFF w katalogu globalnym.',
    reason:
      'Regulamin zabrania reprodukcji, przechowywania i transmisji bez uprzedniej zgody WWFF.',
    url: 'https://wwff.co/directory/',
  },
  {
    name: 'QRZ',
    scope: 'Callbook',
    status: 'rejected',
    statusLabel: 'Odrzucone',
    description:
      'Subskrypcyjny callbook XML; większość funkcji wymaga płatnego konta.',
    reason:
      'Brak darmowej ścieżki, dane tylko do użytku osobistego, zakaz botów i redystrybucji.',
    url: 'https://www.qrz.com',
  },
]

export function externalStatusVariant(status: ExternalSourceStatus) {
  switch (status) {
    case 'pending':
      return 'secondary' as const
    case 'deferred':
      return 'outline' as const
    case 'rejected':
      return 'destructive' as const
    case 'manual':
      return 'outline' as const
  }
}
