/**
 * Every authenticated SPA route covered by the fixture smoke/axe matrix.
 * Routes are grouped roughly in navigation order. Map has no page heading by
 * design (its accessible landmark is the keyboard-focusable map region).
 */
export interface AppRouteCase {
  path: string
  heading?: string
  region?: string
  sectionHeading?: string
}

export const LOGIN_PATH = '/login'
export const LOGIN_HEADING = 'Zaloguj się'

export const APP_ROUTES: readonly AppRouteCase[] = [
  { path: '/', heading: 'Pulpit' },
  { path: '/map', region: 'Mapa stacji' },
  { path: '/bts', heading: 'BTS — stacje bazowe' },
  { path: '/favorites', heading: 'Ulubione' },
  { path: '/notifications', heading: 'Powiadomienia' },
  { path: '/open-data/operators', heading: 'Dane otwarte', sectionHeading: 'Operatorzy' },
  { path: '/open-data/equipment', heading: 'Dane otwarte', sectionHeading: 'Urządzenia' },
  { path: '/open-data/numbering', heading: 'Dane otwarte', sectionHeading: 'Numeracja' },
  { path: '/open-data/satellites', heading: 'Dane otwarte', sectionHeading: 'Satelity' },
  { path: '/open-data/lorawan', heading: 'Dane otwarte', sectionHeading: 'LoRaWAN' },
  { path: '/open-data/air-quality', heading: 'Dane otwarte', sectionHeading: 'Jakość powietrza' },
  { path: '/open-data/dab', heading: 'Dane otwarte', sectionHeading: 'Radiofonia DAB+' },
  { path: '/open-data/dvb', heading: 'Dane otwarte', sectionHeading: 'Telewizja DVB-T' },
  { path: '/open-data/amateur', heading: 'Dane otwarte', sectionHeading: 'Sieci amatorskie' },
  { path: '/open-data/maritime', heading: 'Dane otwarte', sectionHeading: 'Morze' },
  { path: '/open-data/atlas', heading: 'Dane otwarte', sectionHeading: 'Infrastruktura sieci' },
  { path: '/open-data/external', heading: 'Dane otwarte', sectionHeading: 'Linki zewnętrzne' },
  { path: '/network', heading: 'Sieć i miasta' },
  { path: '/network?tab=facilities', heading: 'Sieć i miasta' },
  { path: '/network?tab=routes', heading: 'Sieć i miasta' },
  { path: '/network?tab=landings', heading: 'Sieć i miasta' },
  { path: '/network?tab=connectivity', heading: 'Sieć i miasta' },
  { path: '/network?tab=bandwidth', heading: 'Sieć i miasta' },
  { path: '/network?tab=routing', heading: 'Sieć i miasta' },
  { path: '/network?tab=outages', heading: 'Sieć i miasta' },
  { path: '/network?tab=coverage', heading: 'Sieć i miasta' },
  { path: '/network?tab=history', heading: 'Sieć i miasta' },
  { path: '/network?tab=graph', heading: 'Sieć i miasta' },
  { path: '/analytics', heading: 'Pokrycie' },
  { path: '/changes', heading: 'Zmiany' },
  { path: '/export', heading: 'Zrzut danych' },
  { path: '/export/policy', heading: 'Polityka eksportu danych' },
  { path: '/watchdogs', heading: 'Watchdogi' },
  { path: '/propagation', heading: 'Propagacja' },
  { path: '/tools', heading: 'Narzędzia' },
  { path: '/about', heading: 'O platformie' },
  { path: '/changelog', heading: 'Co nowego' },
  { path: '/settings', heading: 'Ustawienia' },
  { path: '/admin/users', heading: 'Użytkownicy' },
  { path: '/admin/data-status', heading: 'Status danych' },
  { path: '/admin/ingest-runs', heading: 'Historia importów' },
  { path: '/admin/sources', heading: 'Źródła' },
  { path: '/admin/workers', heading: 'Workery' },
  { path: '/admin/manual-imports', heading: 'Importy ręczne' },
  { path: '/admin/web-sdrs', heading: 'WebSDR' },
  { path: '/admin/alerts', heading: 'Alerty' },
  { path: '/admin/audit', heading: 'Dziennik audytu' },
  { path: '/admin/request-log', heading: 'Log zapytań' },
  { path: '/admin/slo', heading: 'SLO i zdrowie' },
  { path: '/admin/flags', heading: 'Flagi systemu' },
  { path: '/admin/network', heading: 'Dane sieci' },
  { path: '/admin/bts', heading: 'Przegląd BTS' },
  { path: '/admin/bts/quality', heading: 'Jakość warstwy BTS' },
  { path: '/admin/bts/operator-aliases', heading: 'Aliasy MNC/operatorów' },
  { path: '/admin/bts/review-queue', heading: 'Kolejka BTS (niejednoznaczne komórki)' },
]
