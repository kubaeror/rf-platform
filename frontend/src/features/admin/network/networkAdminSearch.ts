import {
  normalizeAdminSearch,
  readEnumParam,
  type AdminSearchParseResult,
} from '../adminUrlState'

export const NETWORK_ADMIN_TABS = [
  'sources',
  'imports',
  'conflicts',
  'rules',
  'export',
] as const

export type NetworkAdminTab = (typeof NETWORK_ADMIN_TABS)[number]

export const NETWORK_ADMIN_DEFAULT_TAB: NetworkAdminTab = 'sources'

export interface NetworkAdminSearch {
  tab: NetworkAdminTab
}

export function parseNetworkAdminSearch(
  search: string,
): AdminSearchParseResult<NetworkAdminSearch> {
  const params = new URLSearchParams(normalizeAdminSearch(search))
  const invalid = new Set<string>()
  const tab = readEnumParam(
    params,
    'tab',
    NETWORK_ADMIN_TABS,
    NETWORK_ADMIN_DEFAULT_TAB,
    invalid,
  )
  for (const key of params.keys()) {
    if (key !== 'tab') {
      invalid.add(key)
    }
  }
  return { value: { tab }, invalidKeys: [...invalid] }
}

export function buildNetworkAdminSearch(value: NetworkAdminSearch): URLSearchParams {
  const params = new URLSearchParams()
  if (value.tab !== NETWORK_ADMIN_DEFAULT_TAB) {
    params.set('tab', value.tab)
  }
  return params
}

export const networkAdminSearchCodec = {
  parse: parseNetworkAdminSearch,
  build: buildNetworkAdminSearch,
}
