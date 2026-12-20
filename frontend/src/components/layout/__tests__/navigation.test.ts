import { describe, expect, it } from 'vitest'

import {
  NAV_GROUPS,
  findActiveNavPath,
  getVisibleNavGroups,
  isPathActive,
} from '@/app/navigation'

describe('navigation configuration', () => {
  it('defines the Przegląd, Mapa, Dane, Informacje, and Administracja sections with their destinations', () => {
    expect(NAV_GROUPS.map((group) => group.label)).toEqual([
      'Przegląd',
      'Mapa',
      'Dane',
      'Informacje',
      'Administracja',
    ])

    const overviewGroup = NAV_GROUPS[0]
    expect(overviewGroup.id).toBe('overview')
    expect(overviewGroup.items.map((item) => [item.label, item.to])).toEqual([
      ['Pulpit', '/'],
    ])

    const mapGroup = NAV_GROUPS[1]
    expect(mapGroup.items.map((item) => [item.label, item.to])).toEqual([
      ['Mapa', '/map'],
    ])

    const dataGroup = NAV_GROUPS[2]
    expect(dataGroup.items.map((item) => [item.label, item.to])).toEqual([
      ['BTS', '/bts'],
      ['Ulubione', '/favorites'],
      ['Dane otwarte', '/open-data'],
      ['Sieć i miasta', '/network'],
      ['Pokrycie', '/analytics'],
      ['Zmiany', '/changes'],
      ['Zrzut danych', '/export'],
      ['Watchdogi', '/watchdogs'],
      ['Propagacja', '/propagation'],
      ['Narzędzia', '/tools'],
    ])

    const infoGroup = NAV_GROUPS[3]
    expect(infoGroup.id).toBe('info')
    expect(infoGroup.items.map((item) => [item.label, item.to])).toEqual([
      ['O platformie', '/about'],
    ])

    const adminGroup = NAV_GROUPS[4]
    expect(adminGroup.adminOnly).toBe(true)
    expect(adminGroup.subgroups?.map((group) => group.label)).toEqual([
      'System',
      'BTS',
      'Użytkownicy',
    ])

    const [system, bts, users] = adminGroup.subgroups ?? []
    expect(system.items.map((item) => [item.label, item.to])).toEqual([
      ['Status danych', '/admin/data-status'],
      ['Historia importów', '/admin/ingest-runs'],
      ['Źródła', '/admin/sources'],
      ['Workery', '/admin/workers'],
      ['Importy ręczne', '/admin/manual-imports'],
      ['WebSDR', '/admin/web-sdrs'],
      ['Alerty', '/admin/alerts'],
      ['Dziennik audytu', '/admin/audit'],
      ['Log zapytań', '/admin/request-log'],
      ['SLO i zdrowie', '/admin/slo'],
      ['Flagi systemu', '/admin/flags'],
      ['Dane sieci', '/admin/network'],
    ])
    expect(bts.items.map((item) => [item.label, item.to])).toEqual([
      ['Przegląd BTS', '/admin/bts'],
      ['Jakość BTS', '/admin/bts/quality'],
      ['Aliasy BTS', '/admin/bts/operator-aliases'],
      ['Kolejka BTS', '/admin/bts/review-queue'],
    ])
    expect(users.items.map((item) => [item.label, item.to])).toEqual([
      ['Użytkownicy', '/admin/users'],
    ])
  })

  it('filters admin groups out for regular users without mutating NAV_GROUPS', () => {
    const userGroups = getVisibleNavGroups('user')
    const adminGroups = getVisibleNavGroups('admin')

    expect(userGroups.map((group) => group.label)).toEqual([
      'Przegląd',
      'Mapa',
      'Dane',
      'Informacje',
    ])
    expect(adminGroups.map((group) => group.label)).toEqual([
      'Przegląd',
      'Mapa',
      'Dane',
      'Informacje',
      'Administracja',
    ])
    expect(getVisibleNavGroups(null).map((group) => group.label)).toEqual([
      'Przegląd',
      'Mapa',
      'Dane',
      'Informacje',
    ])
    expect(NAV_GROUPS).toHaveLength(5)
    expect(NAV_GROUPS[4].subgroups).toHaveLength(3)
  })

  it('matches route prefixes only on path boundaries', () => {
    expect(isPathActive('/bts', '/bts')).toBe(true)
    expect(isPathActive('/bts/site-1', '/bts')).toBe(true)
    expect(isPathActive('/bts-extra', '/bts')).toBe(false)
    expect(isPathActive('/admin/bts/quality', '/admin/bts')).toBe(true)
    expect(isPathActive('/admin/bts', '/admin/bts/quality')).toBe(false)
  })

  it('distinguishes the root dashboard from /map and other nested destinations', () => {
    expect(findActiveNavPath('/', 'user')).toBe('/')
    expect(findActiveNavPath('/', 'admin')).toBe('/')
    expect(findActiveNavPath('/map', 'user')).toBe('/map')
    expect(findActiveNavPath('/map', 'admin')).toBe('/map')
    expect(isPathActive('/map', '/')).toBe(false)
    expect(isPathActive('/', '/map')).toBe(false)
  })

  it('picks the longest matching destination for nested routes', () => {
    expect(findActiveNavPath('/admin/bts/quality', 'admin')).toBe(
      '/admin/bts/quality',
    )
    expect(findActiveNavPath('/admin/bts', 'admin')).toBe('/admin/bts')
    expect(findActiveNavPath('/admin/bts/unknown', 'admin')).toBe('/admin/bts')
    expect(findActiveNavPath('/open-data/operators/lte', 'user')).toBe(
      '/open-data',
    )
    expect(findActiveNavPath('/bts', 'user')).toBe('/bts')
    expect(findActiveNavPath('/map', 'user')).toBe('/map')
    expect(findActiveNavPath('/nie-istnieje', 'admin')).toBeNull()
    expect(findActiveNavPath('/admin/bts/quality', 'user')).toBeNull()
  })
})
