import { describe, expect, it } from 'vitest'

import {
  buildNetworkAdminSearch,
  NETWORK_ADMIN_TABS,
  parseNetworkAdminSearch,
} from './networkAdminSearch'

describe('network admin search codec', () => {
  it('defaults to the sources tab and omits the default tab from the URL', () => {
    expect(parseNetworkAdminSearch('')).toEqual({
      value: { tab: 'sources' },
      invalidKeys: [],
    })
    expect(buildNetworkAdminSearch({ tab: 'sources' }).toString()).toBe('')
  })

  it('round-trips every tab and falls back with an invalid key for unknown tabs', () => {
    for (const tab of NETWORK_ADMIN_TABS) {
      const search = buildNetworkAdminSearch({ tab }).toString()
      expect(parseNetworkAdminSearch(search).value.tab).toBe(tab)
    }

    const invalid = parseNetworkAdminSearch('?tab=unknown&extra=1')
    expect(invalid.value.tab).toBe('sources')
    expect(invalid.invalidKeys).toEqual(['tab', 'extra'])
  })
})
