import { describe, expect, it } from 'vitest'

import { searchStatic } from './searchStatic'

describe('searchStatic', () => {
  it('returns every Wave 1 page and open-data section for a regular user, without admin routes', () => {
    const results = searchStatic('', 'user')
    const paths = results.map((item) => item.to)

    expect(paths).toEqual(
      expect.arrayContaining([
        '/',
        '/map',
        '/bts',
        '/favorites',
        '/open-data',
        '/open-data/operators',
        '/open-data/equipment',
        '/open-data/numbering',
        '/open-data/satellites',
        '/open-data/lorawan',
        '/open-data/air-quality',
        '/open-data/dab',
        '/open-data/dvb',
        '/open-data/amateur',
        '/open-data/maritime',
        '/open-data/atlas',
        '/open-data/external',
        '/network',
        '/analytics',
        '/changes',
        '/export',
        '/watchdogs',
        '/propagation',
        '/tools',
        '/about',
        '/changelog',
      ]),
    )

    expect(paths).toContain('/notifications')
    expect(paths).toContain('/settings')
    expect(paths.some((path) => path.startsWith('/admin'))).toBe(false)
    expect(results.find((item) => item.to === '/')?.label).toBe('Pulpit')
    expect(results.find((item) => item.to === '/network')?.label).toBe(
      'Sieć i miasta',
    )
    expect(results.find((item) => item.to === '/open-data/dab')?.label).toBe(
      'Radiofonia DAB+',
    )
    expect(results.find((item) => item.to === '/favorites')?.label).toBe(
      'Ulubione',
    )
    expect(results.find((item) => item.to === '/notifications')?.label).toBe(
      'Powiadomienia',
    )
    expect(results.find((item) => item.to === '/settings')?.label).toBe(
      'Ustawienia',
    )
    expect(results.find((item) => item.to === '/changes')?.label).toBe(
      'Zmiany',
    )
    expect(results.find((item) => item.to === '/export')?.label).toBe(
      'Zrzut danych',
    )
    expect(results.find((item) => item.to === '/changelog')?.label).toBe(
      'Co nowego',
    )
    expect(results.every((item) => item.group === 'pages')).toBe(true)
  })

  it('includes /admin/flags for admins only alongside the other admin routes', () => {
    const adminPaths = searchStatic('', 'admin').map((item) => item.to)
    const regularPaths = searchStatic('', 'user').map((item) => item.to)
    const anonymousPaths = searchStatic('', null).map((item) => item.to)

    expect(adminPaths).toContain('/admin/flags')
    expect(adminPaths).toContain('/changelog')
    expect(regularPaths).not.toContain('/admin/flags')
    expect(anonymousPaths).not.toContain('/admin/flags')
    expect(searchStatic('', 'admin').find((item) => item.to === '/admin/flags')?.label).toBe(
      'Flagi systemu',
    )
  })

  it('includes the existing admin routes only for admins', () => {
    const adminPaths = searchStatic('', 'admin').map((item) => item.to)
    const regularPaths = searchStatic('', 'user').map((item) => item.to)
    const anonymousPaths = searchStatic('', null).map((item) => item.to)

    expect(adminPaths).toEqual(
      expect.arrayContaining([
        '/admin/data-status',
        '/admin/ingest-runs',
        '/admin/sources',
        '/admin/workers',
        '/admin/manual-imports',
        '/admin/web-sdrs',
        '/admin/alerts',
        '/admin/audit',
        '/admin/request-log',
        '/admin/slo',
        '/admin/flags',
        '/admin/bts',
        '/admin/bts/quality',
        '/admin/bts/operator-aliases',
        '/admin/bts/review-queue',
        '/admin/users',
      ]),
    )

    for (const path of [
      '/admin/data-status',
      '/admin/ingest-runs',
      '/admin/sources',
      '/admin/workers',
      '/admin/manual-imports',
      '/admin/web-sdrs',
      '/admin/alerts',
      '/admin/audit',
      '/admin/request-log',
      '/admin/slo',
      '/admin/flags',
      '/admin/bts',
      '/admin/bts/quality',
      '/admin/bts/operator-aliases',
      '/admin/bts/review-queue',
      '/admin/users',
    ]) {
      expect(regularPaths, path).not.toContain(path)
      expect(anonymousPaths, path).not.toContain(path)
    }
  })

  it('matches Polish labels case- and diacritic-insensitively', () => {
    expect(searchStatic('  PULPIT  ').map((item) => item.to)).toEqual(['/'])
    expect(searchStatic('zrodla', 'admin').map((item) => item.to)).toContain(
      '/admin/sources',
    )
    expect(
      searchStatic('jakosc powietrza').map((item) => item.to),
    ).toEqual(['/open-data/air-quality'])
    expect(searchStatic('uzytkownicy', 'admin').map((item) => item.to)).toContain(
      '/admin/users',
    )
    expect(
      searchStatic('dziennik audytu', 'admin').map((item) => item.to),
    ).toEqual(['/admin/audit'])
    expect(
      searchStatic('log zapytan', 'admin').map((item) => item.to),
    ).toEqual(['/admin/request-log'])
    expect(
      searchStatic('slo i zdrowie', 'admin').map((item) => item.to),
    ).toEqual(['/admin/slo'])
    expect(
      searchStatic('flagi systemu', 'admin').map((item) => item.to),
    ).toEqual(['/admin/flags'])
    expect(searchStatic('flagi systemu', 'user')).toEqual([])
    expect(searchStatic('RADIOFONIA dab').map((item) => item.to)).toEqual([
      '/open-data/dab',
    ])
    expect(searchStatic('o platformie').map((item) => item.to)).toEqual([
      '/about',
    ])
    expect(searchStatic('ulubione').map((item) => item.to)).toEqual([
      '/favorites',
    ])
    expect(searchStatic('zmiany').map((item) => item.to)).toEqual(['/changes'])
    expect(searchStatic('powiadomienia').map((item) => item.to)).toEqual([
      '/notifications',
    ])
    expect(searchStatic('ustawienia').map((item) => item.to)).toEqual([
      '/settings',
    ])
    expect(searchStatic('zrzut danych').map((item) => item.to)).toEqual([
      '/export',
    ])
    expect(searchStatic('co nowego').map((item) => item.to)).toEqual([
      '/changelog',
    ])
    expect(searchStatic('CHANGELOG').map((item) => item.to)).toEqual([])
  })

  it('matches open-data sections and returns no results for unknown text', () => {
    expect(searchStatic('operatorzy').map((item) => item.to)).toEqual([
      '/open-data/operators',
    ])
    expect(searchStatic('morze').map((item) => item.to)).toEqual([
      '/open-data/maritime',
    ])
    expect(searchStatic('zupełnie nieznana fraza')).toEqual([])
  })

  it('does not expose admin entries when a regular user searches an admin label', () => {
    expect(searchStatic('status danych', 'user')).toEqual([])
    expect(searchStatic('workery', 'user')).toEqual([])
    expect(searchStatic('dziennik audytu', 'user')).toEqual([])
    expect(searchStatic('log zapytan', 'user')).toEqual([])
    expect(searchStatic('slo i zdrowie', 'user')).toEqual([])
    expect(searchStatic('workery', 'admin').map((item) => item.to)).toEqual([
      '/admin/workers',
    ])
  })
})
