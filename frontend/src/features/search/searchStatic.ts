import { OPEN_DATA_SECTIONS } from '@/features/open-data/sections'
import type { Role } from '@/types/api'

export interface StaticSearchItem {
  id: string
  label: string
  to: string
  group: 'pages'
}

interface StaticSearchEntry extends StaticSearchItem {
  adminOnly?: boolean
}

const STATIC_ENTRIES: readonly StaticSearchEntry[] = [
  { id: 'page-dashboard', label: 'Pulpit', to: '/', group: 'pages' },
  { id: 'page-map', label: 'Mapa', to: '/map', group: 'pages' },
  { id: 'page-bts', label: 'BTS', to: '/bts', group: 'pages' },
  {
    id: 'page-favorites',
    label: 'Ulubione',
    to: '/favorites',
    group: 'pages',
  },
  {
    id: 'page-notifications',
    label: 'Powiadomienia',
    to: '/notifications',
    group: 'pages',
  },
  {
    id: 'page-open-data',
    label: 'Dane otwarte',
    to: '/open-data',
    group: 'pages',
  },
  ...OPEN_DATA_SECTIONS.map((section) => ({
    id: `open-data-${section.id}`,
    label: section.label,
    to: `/open-data/${section.id}`,
    group: 'pages' as const,
  })),
  { id: 'page-network', label: 'Sieć i miasta', to: '/network', group: 'pages' },
  { id: 'page-analytics', label: 'Pokrycie', to: '/analytics', group: 'pages' },
  { id: 'page-changes', label: 'Zmiany', to: '/changes', group: 'pages' },
  { id: 'page-export', label: 'Zrzut danych', to: '/export', group: 'pages' },
  {
    id: 'page-watchdogs',
    label: 'Watchdogi',
    to: '/watchdogs',
    group: 'pages',
  },
  {
    id: 'page-propagation',
    label: 'Propagacja',
    to: '/propagation',
    group: 'pages',
  },
  { id: 'page-tools', label: 'Narzędzia', to: '/tools', group: 'pages' },
  { id: 'page-about', label: 'O platformie', to: '/about', group: 'pages' },
  { id: 'page-changelog', label: 'Co nowego', to: '/changelog', group: 'pages' },
  { id: 'page-settings', label: 'Ustawienia', to: '/settings', group: 'pages' },
  {
    id: 'admin-data-status',
    label: 'Status danych',
    to: '/admin/data-status',
    group: 'pages',
    adminOnly: true,
  },
  {
    id: 'admin-ingest-runs',
    label: 'Historia importów',
    to: '/admin/ingest-runs',
    group: 'pages',
    adminOnly: true,
  },
  {
    id: 'admin-sources',
    label: 'Źródła',
    to: '/admin/sources',
    group: 'pages',
    adminOnly: true,
  },
  {
    id: 'admin-workers',
    label: 'Workery',
    to: '/admin/workers',
    group: 'pages',
    adminOnly: true,
  },
  {
    id: 'admin-manual-imports',
    label: 'Importy ręczne',
    to: '/admin/manual-imports',
    group: 'pages',
    adminOnly: true,
  },
  {
    id: 'admin-web-sdrs',
    label: 'WebSDR',
    to: '/admin/web-sdrs',
    group: 'pages',
    adminOnly: true,
  },
  {
    id: 'admin-alerts',
    label: 'Alerty',
    to: '/admin/alerts',
    group: 'pages',
    adminOnly: true,
  },
  {
    id: 'admin-audit',
    label: 'Dziennik audytu',
    to: '/admin/audit',
    group: 'pages',
    adminOnly: true,
  },
  {
    id: 'admin-request-log',
    label: 'Log zapytań',
    to: '/admin/request-log',
    group: 'pages',
    adminOnly: true,
  },
  {
    id: 'admin-slo',
    label: 'SLO i zdrowie',
    to: '/admin/slo',
    group: 'pages',
    adminOnly: true,
  },
  {
    id: 'admin-flags',
    label: 'Flagi systemu',
    to: '/admin/flags',
    group: 'pages',
    adminOnly: true,
  },
  {
    id: 'admin-bts',
    label: 'Przegląd BTS',
    to: '/admin/bts',
    group: 'pages',
    adminOnly: true,
  },
  {
    id: 'admin-bts-quality',
    label: 'Jakość BTS',
    to: '/admin/bts/quality',
    group: 'pages',
    adminOnly: true,
  },
  {
    id: 'admin-bts-aliasy',
    label: 'Aliasy BTS',
    to: '/admin/bts/operator-aliases',
    group: 'pages',
    adminOnly: true,
  },
  {
    id: 'admin-bts-review-queue',
    label: 'Kolejka BTS',
    to: '/admin/bts/review-queue',
    group: 'pages',
    adminOnly: true,
  },
  {
    id: 'admin-users',
    label: 'Użytkownicy',
    to: '/admin/users',
    group: 'pages',
    adminOnly: true,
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

/**
 * Search static pages/sections. Entries for admin-only routes are returned
 * only for an admin role; routes that do not exist are intentionally absent.
 */
export function searchStatic(
  query: string,
  role: Role | null | undefined = null,
): StaticSearchItem[] {
  const isAdmin = role === 'admin'
  const normalizedQuery = foldText(query.trim().replace(/\s+/g, ' '))

  return STATIC_ENTRIES.filter(
    (entry) =>
      (!entry.adminOnly || isAdmin) &&
      (normalizedQuery.length === 0 ||
        foldText(entry.label).includes(normalizedQuery)),
  ).map(({ id, label, to, group }) => ({ id, label, to, group }))
}
