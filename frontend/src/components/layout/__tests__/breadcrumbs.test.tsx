import { screen, waitFor, within } from '@testing-library/react'
import { Outlet } from 'react-router-dom'
import { beforeEach, describe, expect, it } from 'vitest'

import { Breadcrumbs } from '@/components/layout/breadcrumbs'
import { useAuth } from '@/features/auth/useAuth'
import {
  ADMIN_USER,
  REGULAR_USER,
  renderWithDataRouter,
} from './test-utils'

beforeEach(() => {
  window.localStorage.clear()
})

function RoleProbe() {
  const { user } = useAuth()

  return <span data-testid="auth-role">{user?.role ?? 'loading'}</span>
}

function BreadcrumbLayout() {
  return (
    <>
      <Breadcrumbs />
      <Outlet />
      <RoleProbe />
    </>
  )
}

describe('Breadcrumbs', () => {
  it('renders the nested admin BTS trail with a linked ancestor and current page', async () => {
    renderWithDataRouter(
      [
        {
          element: <BreadcrumbLayout />,
          children: [
            {
              path: '/admin/bts',
              element: <div>Przegląd BTS</div>,
              handle: { title: 'Przegląd BTS', breadcrumb: 'Przegląd BTS' },
            },
            {
              path: '/admin/bts/quality',
              element: <div>Jakość BTS</div>,
              handle: {
                title: 'Jakość warstwy BTS',
                breadcrumb: 'Jakość BTS',
              },
            },
          ],
        },
      ],
      { initialEntries: ['/admin/bts/quality'] },
    )

    const nav = await screen.findByRole('navigation', {
      name: 'Ścieżka nawigacji',
    })
    await within(nav).findByRole('link', { name: 'Przegląd BTS' })
    const items = within(nav).getAllByRole('listitem')

    expect(items.map((item) => item.textContent)).toEqual([
      'Administracja',
      'Przegląd BTS',
      'Jakość BTS',
    ])
    const overviewLink = within(nav).getByRole('link', {
      name: 'Przegląd BTS',
    })
    expect(overviewLink).toHaveAttribute('href', '/admin/bts')
    expect(overviewLink).toHaveClass(
      'inline-flex',
      'pointer-coarse:min-h-11',
      'pointer-coarse:min-w-11',
    )
    expect(
      within(nav).queryByRole('link', { name: 'Administracja' }),
    ).not.toBeInTheDocument()
    expect(within(nav).getByText('Administracja')).not.toHaveAttribute(
      'aria-current',
    )

    const current = within(nav).getByText('Jakość BTS')
    expect(current).toHaveAttribute('aria-current', 'page')
    expect(
      within(nav).queryByRole('link', { name: 'Jakość BTS' }),
    ).not.toBeInTheDocument()
  })

  it('derives labels from nested route handles when parents define them', async () => {
    renderWithDataRouter(
      [
        {
          path: '/admin',
          element: <BreadcrumbLayout />,
          handle: { title: 'Administracja', breadcrumb: 'Administracja' },
          children: [
            {
              path: '/admin/bts',
              handle: { title: 'Przegląd BTS', breadcrumb: 'Przegląd BTS' },
              children: [
                {
                  path: '/admin/bts/quality',
                  element: <div>Jakość BTS</div>,
                  handle: {
                    title: 'Jakość warstwy BTS',
                    breadcrumb: 'Jakość BTS',
                  },
                },
              ],
            },
          ],
        },
      ],
      { initialEntries: ['/admin/bts/quality'] },
    )

    const nav = await screen.findByRole('navigation', {
      name: 'Ścieżka nawigacji',
    })
    const items = within(nav).getAllByRole('listitem')

    expect(items.map((item) => item.textContent)).toEqual([
      'Administracja',
      'Przegląd BTS',
      'Jakość BTS',
    ])
    expect(
      within(nav).getByRole('link', { name: 'Administracja' }),
    ).toHaveAttribute('href', '/admin')
    expect(
      within(nav).getByRole('link', { name: 'Przegląd BTS' }),
    ).toHaveAttribute('href', '/admin/bts')
    expect(within(nav).getByText('Jakość BTS')).toHaveAttribute(
      'aria-current',
      'page',
    )
  })

  it('includes the Dane section for data routes', async () => {
    renderWithDataRouter(
      [
        {
          element: <BreadcrumbLayout />,
          children: [
            {
              path: '/bts',
              element: <div>BTS</div>,
              handle: { title: 'BTS — stacje bazowe', breadcrumb: 'BTS' },
            },
          ],
        },
      ],
      { initialEntries: ['/bts'] },
    )

    const nav = await screen.findByRole('navigation', {
      name: 'Ścieżka nawigacji',
    })

    expect(
      within(nav)
        .getAllByRole('listitem')
        .map((item) => item.textContent),
    ).toEqual(['Dane', 'BTS'])
    expect(within(nav).getByText('BTS')).toHaveAttribute('aria-current', 'page')
  })

  it('links the parent open-data item for nested open-data subroutes', async () => {
    renderWithDataRouter(
      [
        {
          element: <BreadcrumbLayout />,
          children: [
            {
              path: '/open-data/operators',
              element: <div>Operatorzy</div>,
              handle: { title: 'Operatorzy', breadcrumb: 'Operatorzy' },
            },
          ],
        },
      ],
      { initialEntries: ['/open-data/operators'] },
    )

    const nav = await screen.findByRole('navigation', {
      name: 'Ścieżka nawigacji',
    })

    expect(
      within(nav)
        .getAllByRole('listitem')
        .map((item) => item.textContent),
    ).toEqual(['Dane', 'Dane otwarte', 'Operatorzy'])
    expect(
      within(nav).getByRole('link', { name: 'Dane otwarte' }),
    ).toHaveAttribute('href', '/open-data')
    expect(within(nav).getByText('Operatorzy')).toHaveAttribute(
      'aria-current',
      'page',
    )
  })

  it('falls back to the label map for /map and sections without handles', async () => {
    renderWithDataRouter(
      [
        {
          element: <BreadcrumbLayout />,
          children: [
            { path: '/map', element: <div>Mapa</div> },
          ],
        },
      ],
      { initialEntries: ['/map'] },
    )

    const nav = await screen.findByRole('navigation', {
      name: 'Ścieżka nawigacji',
    })

    expect(
      within(nav)
        .getAllByRole('listitem')
        .map((item) => item.textContent),
    ).toEqual(['Mapa'])
    expect(within(nav).getByText('Mapa')).toHaveAttribute(
      'aria-current',
      'page',
    )
  })

  it('does not expose admin ancestor links to regular users', async () => {
    renderWithDataRouter(
      [
        {
          element: <BreadcrumbLayout />,
          children: [
            {
              path: '/admin/bts/quality',
              element: <div>Jakość BTS</div>,
              handle: {
                title: 'Jakość warstwy BTS',
                breadcrumb: 'Jakość BTS',
              },
            },
          ],
        },
      ],
      {
        initialEntries: ['/admin/bts/quality'],
        user: REGULAR_USER,
      },
    )

    await waitFor(() => {
      expect(screen.getByTestId('auth-role')).toHaveTextContent('user')
    })
    const nav = screen.getByRole('navigation', {
      name: 'Ścieżka nawigacji',
    })

    expect(
      within(nav).queryByRole('link', { name: 'Przegląd BTS' }),
    ).not.toBeInTheDocument()
    expect(
      within(nav).queryByText('Administracja'),
    ).not.toBeInTheDocument()
    expect(within(nav).getByText('Jakość BTS')).toHaveAttribute(
      'aria-current',
      'page',
    )
  })

  it('does not expose the Administracja section label to regular users', async () => {
    renderWithDataRouter(
      [
        {
          element: <BreadcrumbLayout />,
          children: [
            {
              path: '/admin/users',
              element: <div>Użytkownicy</div>,
              handle: { title: 'Użytkownicy', breadcrumb: 'Użytkownicy' },
            },
          ],
        },
      ],
      {
        initialEntries: ['/admin/users'],
        user: REGULAR_USER,
      },
    )

    await waitFor(() => {
      expect(screen.getByTestId('auth-role')).toHaveTextContent('user')
    })
    const nav = screen.getByRole('navigation', {
      name: 'Ścieżka nawigacji',
    })

    expect(
      within(nav)
        .getAllByRole('listitem')
        .map((item) => item.textContent),
    ).toEqual(['Użytkownicy'])
    expect(
      within(nav).queryByText('Administracja'),
    ).not.toBeInTheDocument()
  })

  it('renders no admin link for an admin on nested admin routes', async () => {
    renderWithDataRouter(
      [
        {
          element: <BreadcrumbLayout />,
          children: [
            {
              path: '/admin/bts/quality',
              element: <div>Jakość BTS</div>,
              handle: {
                title: 'Jakość warstwy BTS',
                breadcrumb: 'Jakość BTS',
              },
            },
          ],
        },
      ],
      {
        initialEntries: ['/admin/bts/quality'],
        user: ADMIN_USER,
      },
    )

    const nav = await screen.findByRole('navigation', {
      name: 'Ścieżka nawigacji',
    })

    expect(
      await within(nav).findByRole('link', { name: 'Przegląd BTS' }),
    ).toHaveAttribute('href', '/admin/bts')
  })
})
