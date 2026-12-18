import { act, render, screen } from '@testing-library/react'
import { afterEach, describe, expect, it } from 'vitest'

import { formatDateTime } from '@/lib/format'

import { OfflineBanner } from './OfflineBanner'

afterEach(() => {
  Reflect.deleteProperty(window.navigator, 'onLine')
})

function setNavigatorOnline(online: boolean) {
  Object.defineProperty(window.navigator, 'onLine', {
    configurable: true,
    value: online,
  })
}

function dispatchOffline() {
  act(() => {
    window.dispatchEvent(new Event('offline'))
  })
}

function dispatchOnline() {
  act(() => {
    window.dispatchEvent(new Event('online'))
  })
}

function dispatchCacheHit(cachedAt: number) {
  act(() => {
    window.dispatchEvent(
      new CustomEvent('rf:cache-hit', {
        detail: {
          key: '/api/v1/stations',
          path: '/api/v1/stations',
          cachedAt,
        },
      }),
    )
  })
}

function dispatchNetworkOk() {
  act(() => {
    window.dispatchEvent(new Event('rf:network-ok'))
  })
}

describe('OfflineBanner', () => {
  it('stays hidden while online without cache hits', () => {
    render(<OfflineBanner />)

    expect(screen.queryByRole('status')).not.toBeInTheDocument()
  })

  it('shows the no-cache offline message on offline events', () => {
    render(<OfflineBanner />)

    dispatchOffline()

    const status = screen.getByRole('status')
    expect(status).toHaveTextContent(
      'Jesteś offline — część danych może być niedostępna',
    )
  })

  it('shows the offline message immediately when navigator starts offline', () => {
    setNavigatorOnline(false)

    render(<OfflineBanner />)

    expect(screen.getByRole('status')).toHaveTextContent(
      'Jesteś offline — część danych może być niedostępna',
    )
  })

  it('shows the cached data message with the last update time on cache-hit', () => {
    render(<OfflineBanner />)
    const cachedAt = Date.parse('2026-12-14T10:30:00Z')

    dispatchOffline()
    dispatchCacheHit(cachedAt)

    const status = screen.getByRole('status')
    expect(status).toHaveTextContent(
      `Brak połączenia z API — pokazano dane z lokalnego cache (ostatnia aktualizacja: ${formatDateTime(
        new Date(cachedAt).toISOString(),
      )})`,
    )
  })

  it('shows the cache-hit message even when the browser reports online but the API is unreachable', () => {
    render(<OfflineBanner />)
    const cachedAt = Date.parse('2026-12-14T10:30:00Z')

    dispatchCacheHit(cachedAt)

    expect(screen.getByRole('status')).toHaveTextContent(
      /Brak połączenia z API — pokazano dane z lokalnego cache/,
    )
  })

  it('hides on rf:network-ok and clears a cache-hit notice', () => {
    render(<OfflineBanner />)
    dispatchOffline()
    dispatchCacheHit(Date.parse('2026-12-14T10:30:00Z'))
    expect(screen.getByRole('status')).toBeInTheDocument()

    dispatchNetworkOk()

    expect(screen.queryByRole('status')).not.toBeInTheDocument()
  })

  it('hides on the online event and clears a cache-hit notice', () => {
    render(<OfflineBanner />)
    dispatchOffline()
    dispatchCacheHit(Date.parse('2026-12-14T10:30:00Z'))

    dispatchOnline()

    expect(screen.queryByRole('status')).not.toBeInTheDocument()
  })

  it('shows the no-cache offline message again after going offline following network-ok', () => {
    render(<OfflineBanner />)
    dispatchOffline()
    dispatchCacheHit(Date.parse('2026-12-14T10:30:00Z'))
    dispatchNetworkOk()

    dispatchOffline()

    expect(screen.getByRole('status')).toHaveTextContent(
      'Jesteś offline — część danych może być niedostępna',
    )
  })
})
