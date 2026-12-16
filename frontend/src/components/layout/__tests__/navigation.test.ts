import { describe, expect, it } from 'vitest'

import {
  NAV_GROUPS,
  findActiveNavPath,
  getVisibleNavGroups,
  isPathActive,
} from '@/app/navigation'

describe('navigation configuration', () => {
  it('defines the Mapa, Dane, and Administracja sections with their destinations', () => {
    expect(NAV_GROUPS.map((group) => group.label)).toEqual([
      'Mapa',
      'Dane',
      'Administracja',
    ])

    const mapGroup = NAV_GROUPS[0]
    expect(mapGroup.items.map((item) => [item.label, item.to])).toEqual([
      ['Mapa', '/map'],
    ])

    const dataGroup = NAV_GROUPS[1]
    expect(dataGroup.items.map((item) => [item.label, item.to])).toEqual([
      ['BTS', '/bts'],
      ['Dane otwarte', '/open-data'],
      ['Pokrycie', '/analytics'],
      ['Watchdogi', '/watchdogs'],
      ['Propagacja', '/propagation'],
    ])

    const adminGroup = NAV_GROUPS[2]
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

    expect(userGroups.map((group) => group.label)).toEqual(['Mapa', 'Dane'])
    expect(adminGroups.map((group) => group.label)).toEqual([
      'Mapa',
      'Dane',
      'Administracja',
    ])
    expect(getVisibleNavGroups(null).map((group) => group.label)).toEqual([
      'Mapa',
      'Dane',
    ])
    expect(NAV_GROUPS).toHaveLength(3)
    expect(NAV_GROUPS[2].subgroups).toHaveLength(3)
  })

  it('matches route prefixes only on path boundaries', () => {
    expect(isPathActive('/bts', '/bts')).toBe(true)
    expect(isPathActive('/bts/site-1', '/bts')).toBe(true)
    expect(isPathActive('/bts-extra', '/bts')).toBe(false)
    expect(isPathActive('/admin/bts/quality', '/admin/bts')).toBe(true)
    expect(isPathActive('/admin/bts', '/admin/bts/quality')).toBe(false)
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
