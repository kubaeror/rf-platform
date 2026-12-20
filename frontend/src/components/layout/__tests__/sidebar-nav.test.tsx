import { screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { useLocation } from 'react-router-dom'
import { afterEach, beforeAll, beforeEach, describe, expect, it } from 'vitest'

import { SidebarNav } from '@/components/layout/sidebar-nav'
import { useAuth } from '@/features/auth/useAuth'
import { renderWithProviders } from '@/test/render'
import {
  ADMIN_USER,
  REGULAR_USER,
  mockMe,
} from './test-utils'

beforeAll(() => {
  Element.prototype.hasPointerCapture = () => false
  Element.prototype.setPointerCapture = () => {}
  Element.prototype.releasePointerCapture = () => {}
  Element.prototype.scrollIntoView = () => {}
})

beforeEach(() => {
  window.localStorage.clear()
})

afterEach(() => {
  window.localStorage.clear()
})

function AuthProbe() {
  const { user } = useAuth()

  return <span data-testid="user-role">{user?.role ?? 'loading'}</span>
}

function LocationDisplay() {
  const location = useLocation()

  return (
    <span data-testid="location">
      {location.pathname}
      {location.search}
    </span>
  )
}

describe('SidebarNav', () => {
  it('renders all navigation groups, subgroups, and destinations with roles', async () => {
    renderWithProviders(<SidebarNav />, { route: '/map' })

    const nav = await screen.findByRole('navigation', { name: 'Menu główne' })
    await within(nav).findByRole('group', { name: 'Administracja' })

    for (const groupName of [
      'Przegląd',
      'Mapa',
      'Dane',
      'Informacje',
      'Administracja',
      'System',
      'BTS',
      'Użytkownicy',
    ]) {
      expect(
        within(nav).getByRole('group', { name: groupName }),
      ).toBeInTheDocument()
    }

    const expectedLinks: Array<[string, string]> = [
      ['Pulpit', '/'],
      ['Mapa', '/map'],
      ['BTS', '/bts'],
      ['Ulubione', '/favorites'],
      ['Dane otwarte', '/open-data'],
      ['Pokrycie', '/analytics'],
      ['Zmiany', '/changes'],
      ['Zrzut danych', '/export'],
      ['Watchdogi', '/watchdogs'],
      ['Propagacja', '/propagation'],
      ['O platformie', '/about'],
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
      ['Przegląd BTS', '/admin/bts'],
      ['Jakość BTS', '/admin/bts/quality'],
      ['Aliasy BTS', '/admin/bts/operator-aliases'],
      ['Kolejka BTS', '/admin/bts/review-queue'],
      ['Użytkownicy', '/admin/users'],
    ]

    for (const [label, href] of expectedLinks) {
      const link = within(nav).getByRole('link', { name: label })
      expect(link).toHaveAttribute('href', href)
      expect(link).toHaveClass(
        'focus-visible:ring-3',
        'pointer-coarse:min-h-11',
        'pointer-coarse:min-w-11',
      )
      expect(link.querySelector('svg')).toHaveAttribute('aria-hidden', 'true')
    }
  })

  it.each([
    ['/', 'Pulpit'],
    ['/map', 'Mapa'],
    ['/bts', 'BTS'],
    ['/open-data/operators', 'Dane otwarte'],
    ['/changes', 'Zmiany'],
    ['/admin/bts', 'Przegląd BTS'],
    ['/admin/bts/quality', 'Jakość BTS'],
    ['/admin/bts/review-queue', 'Kolejka BTS'],
    ['/admin/network', 'Dane sieci'],
  ])('marks the most specific item active on %s', async (route, label) => {
    renderWithProviders(<SidebarNav />, { route })

    const nav = await screen.findByRole('navigation', { name: 'Menu główne' })
    const active = await within(nav).findByRole('link', { name: label })

    expect(active).toHaveAttribute('aria-current', 'page')
    expect(
      nav.querySelectorAll('[aria-current="page"]'),
    ).toHaveLength(1)
  })

  it('does not mark the BTS overview active on a nested BTS admin route', async () => {
    renderWithProviders(<SidebarNav />, { route: '/admin/bts/quality' })

    const nav = await screen.findByRole('navigation', { name: 'Menu główne' })
    const overview = await within(nav).findByRole('link', {
      name: 'Przegląd BTS',
    })
    const quality = within(nav).getByRole('link', { name: 'Jakość BTS' })

    expect(overview).not.toHaveAttribute('aria-current')
    expect(quality).toHaveAttribute('aria-current', 'page')
  })

  it('shows the administration section for admins', async () => {
    mockMe(ADMIN_USER)
    renderWithProviders(<SidebarNav />, { route: '/map' })

    const nav = await screen.findByRole('navigation', { name: 'Menu główne' })
    expect(
      await within(nav).findByRole('link', { name: 'Status danych' }),
    ).toHaveAttribute('href', '/admin/data-status')
    expect(within(nav).getByRole('link', { name: 'Użytkownicy' })).toHaveAttribute(
      'href',
      '/admin/users',
    )
    expect(
      within(nav).getByRole('group', { name: 'Administracja' }),
    ).toBeInTheDocument()
  })

  it('hides administration links and groups for regular users', async () => {
    mockMe(REGULAR_USER)
    renderWithProviders(
      <>
        <SidebarNav />
        <AuthProbe />
      </>,
      { route: '/map' },
    )

    await waitFor(() => {
      expect(screen.getByTestId('user-role')).toHaveTextContent('user')
    })

    const nav = screen.getByRole('navigation', { name: 'Menu główne' })
    expect(within(nav).getByRole('link', { name: 'BTS' })).toBeInTheDocument()
    expect(
      within(nav).queryByRole('link', { name: 'Status danych' }),
    ).not.toBeInTheDocument()
    expect(
      within(nav).queryByRole('link', { name: 'Użytkownicy' }),
    ).not.toBeInTheDocument()
    expect(
      within(nav).queryByRole('group', { name: 'Administracja' }),
    ).not.toBeInTheDocument()
  })

  it('keeps icon-only collapsed links accessible and exposes tooltips', async () => {
    mockMe(ADMIN_USER)
    const user = userEvent.setup()
    renderWithProviders(<SidebarNav collapsed />, { route: '/map' })

    const nav = await screen.findByRole('navigation', { name: 'Menu główne' })
    const bts = await within(nav).findByRole('link', { name: 'BTS' })

    expect(bts).toHaveAttribute('href', '/bts')
    expect(bts).toHaveClass('pointer-coarse:min-h-11', 'pointer-coarse:min-w-11')
    expect(within(bts).getByText('BTS')).toHaveClass('sr-only')
    expect(
      within(nav).getByRole('group', { name: 'Administracja' }),
    ).toBeInTheDocument()

    await user.hover(bts)

    expect(await screen.findByRole('tooltip')).toHaveTextContent('BTS')
  })

  it('supports keyboard navigation and activates links with Enter', async () => {
    mockMe(ADMIN_USER)
    const user = userEvent.setup()
    renderWithProviders(
      <>
        <SidebarNav />
        <LocationDisplay />
      </>,
      { route: '/analytics' },
    )

    const link = await screen.findByRole('link', { name: 'Watchdogi' })

    link.focus()
    expect(link).toHaveFocus()
    await user.keyboard('{Enter}')

    await waitFor(() => {
      expect(screen.getByTestId('location')).toHaveTextContent('/watchdogs')
    })
    expect(screen.getByRole('link', { name: 'Watchdogi' })).toHaveAttribute(
      'aria-current',
      'page',
    )
  })
})
