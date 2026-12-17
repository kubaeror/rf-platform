import { screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { useLocation } from 'react-router-dom'
import { beforeAll, beforeEach, describe, expect, it } from 'vitest'

import { MobileBottomNav } from '@/components/layout/mobile-bottom-nav'
import { useAuth } from '@/features/auth/useAuth'
import { renderWithProviders } from '@/test/render'
import { ADMIN_USER, REGULAR_USER, mockMe } from './test-utils'

beforeAll(() => {
  Element.prototype.hasPointerCapture = () => false
  Element.prototype.setPointerCapture = () => {}
  Element.prototype.releasePointerCapture = () => {}
  Element.prototype.scrollIntoView = () => {}
})

beforeEach(() => {
  window.localStorage.clear()
})

function LocationDisplay() {
  const location = useLocation()

  return <span data-testid="location">{location.pathname}</span>
}

function AuthProbe() {
  const { user } = useAuth()

  return <span data-testid="user-role">{user?.role ?? 'loading'}</span>
}

describe('MobileBottomNav', () => {
  it('renders the primary mobile destinations and search/More actions with active state and coarse touch targets', async () => {
    mockMe(ADMIN_USER)
    const user = userEvent.setup()

    renderWithProviders(
      <>
        <MobileBottomNav />
        <LocationDisplay />
      </>,
      { route: '/bts' },
    )

    const nav = screen.getByRole('navigation', {
      name: 'Nawigacja mobilna',
    })
    const links: Array<[string, string]> = [
      ['Mapa', '/map'],
      ['BTS', '/bts'],
      ['Dane', '/open-data'],
      ['Watchdogi', '/watchdogs'],
    ]

    expect(within(nav).getAllByRole('link')).toHaveLength(4)

    for (const [label, href] of links) {
      const link = within(nav).getByRole('link', { name: label })
      expect(link).toHaveAttribute('href', href)
      expect(link).toHaveClass('pointer-coarse:min-h-11')
    }

    expect(within(nav).getByRole('link', { name: 'BTS' })).toHaveAttribute(
      'aria-current',
      'page',
    )

    const search = within(nav).getByRole('button', { name: 'Szukaj' })
    expect(search).toHaveAttribute('aria-haspopup', 'dialog')

    const more = within(nav).getByRole('button', { name: 'Więcej' })
    expect(more).toHaveAttribute('aria-haspopup', 'dialog')
    expect(more).toHaveAttribute('aria-expanded', 'false')

    await user.click(more)

    const dialog = await screen.findByRole('dialog', { name: 'Więcej' })
    expect(
      within(dialog).getByRole('navigation', { name: 'Wszystkie strony' }),
    ).toBeInTheDocument()
    expect(more).toHaveAttribute('aria-expanded', 'true')

    await user.click(
      within(dialog).getByRole('link', { name: 'Status danych' }),
    )

    await waitFor(() => {
      expect(screen.queryByRole('dialog')).not.toBeInTheDocument()
    })
    expect(screen.getByTestId('location')).toHaveTextContent(
      '/admin/data-status',
    )
  })

  it('marks Więcej active on routes outside the primary destinations', async () => {
    mockMe(ADMIN_USER)

    renderWithProviders(<MobileBottomNav />, { route: '/analytics' })

    const nav = screen.getByRole('navigation', {
      name: 'Nawigacja mobilna',
    })
    const more = within(nav).getByRole('button', { name: 'Więcej' })

    expect(more).toHaveAttribute('data-active', 'true')
    expect(nav.querySelectorAll('[aria-current="page"]')).toHaveLength(0)
  })

  it('shows full nav but no admin links in the More sheet for regular users', async () => {
    mockMe(REGULAR_USER)
    const user = userEvent.setup()

    renderWithProviders(
      <>
        <MobileBottomNav />
        <AuthProbe />
      </>,
      { route: '/bts' },
    )

    await waitFor(() => {
      expect(screen.getByTestId('user-role')).toHaveTextContent('user')
    })

    await user.click(screen.getByRole('button', { name: 'Więcej' }))
    const dialog = await screen.findByRole('dialog', { name: 'Więcej' })
    const sheetNav = within(dialog).getByRole('navigation', {
      name: 'Wszystkie strony',
    })

    expect(within(sheetNav).getByRole('link', { name: 'BTS' })).toBeInTheDocument()
    expect(
      within(sheetNav).queryByRole('link', { name: 'Status danych' }),
    ).not.toBeInTheDocument()
    expect(
      within(sheetNav).queryByRole('group', { name: 'Administracja' }),
    ).not.toBeInTheDocument()
  })
})
