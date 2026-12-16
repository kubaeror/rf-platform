import { act, fireEvent, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { http, HttpResponse } from 'msw'
import { StrictMode, useState } from 'react'
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest'

import { UsersPage as AdminUsersPage } from '@/features/admin/UsersPage'
import { server } from '@/test/msw'
import { renderApp, renderWithProviders } from '@/test/render'
import type { Role, UserSummary } from '@/types/api'

import { UserDialog } from './UserDialog'

const USER_PAGE_SIZE = 20

const requests: URL[] = []

beforeAll(() => {
  // Radix Select/DropdownMenu use pointer-capture and scroll APIs that jsdom
  // does not implement.
  Element.prototype.hasPointerCapture = () => false
  Element.prototype.setPointerCapture = () => {}
  Element.prototype.releasePointerCapture = () => {}
  Element.prototype.scrollIntoView = () => {}
})

beforeEach(() => {
  requests.length = 0
})

afterEach(() => {
  vi.unstubAllGlobals()
  vi.restoreAllMocks()
})

function installMobileMatchMedia() {
  vi.stubGlobal(
    'matchMedia',
    vi.fn((query: string) => ({
      matches: query === '(max-width: 767px)',
      media: query,
      onchange: null,
      addEventListener: vi.fn(),
      removeEventListener: vi.fn(),
      addListener: vi.fn(),
      removeListener: vi.fn(),
      dispatchEvent: vi.fn(() => false),
    })),
  )
}

function makeUser(overrides: Partial<UserSummary> = {}): UserSummary {
  return {
    id: 'user-1',
    username: 'anna',
    role: 'admin',
    is_active: true,
    last_login_at: '2026-10-01T10:30:00Z',
    created_at: '2026-01-15T08:00:00Z',
    ...overrides,
  }
}

function meHandler(role: Role) {
  return http.get('/api/v1/auth/me', () =>
    HttpResponse.json({
      user: { id: 'admin-1', username: 'admin', role },
    }),
  )
}

function usersHandler(users: UserSummary[], total = users.length) {
  return http.get('/api/v1/admin/users', ({ request }) => {
    requests.push(new URL(request.url))

    return HttpResponse.json({ users, total })
  })
}

function renderPage(route = '/admin/users') {
  return renderApp({ route })
}

async function openUserAction(
  user: ReturnType<typeof userEvent.setup>,
  username: string,
  action: string,
) {
  await user.click(
    screen.getByRole('button', { name: `Akcje dla ${username}` }),
  )
  await user.click(await screen.findByRole('menuitem', { name: action }))
}

async function chooseRole(
  user: ReturnType<typeof userEvent.setup>,
  role: string,
) {
  await user.click(screen.getByRole('combobox', { name: 'Rola' }))
  await user.click(await screen.findByRole('option', { name: role }))
}

describe('AdminUsersPage', () => {
  it('shows the user table to an admin', async () => {
    server.use(
      usersHandler([
        makeUser(),
        makeUser({ id: 'user-2', username: 'bob', role: 'user' }),
      ]),
    )

    renderPage()

    expect(await screen.findByText('anna')).toBeInTheDocument()
    expect(screen.getByText('bob')).toBeInTheDocument()
    expect(screen.getByText('Administrator')).toBeInTheDocument()
    expect(screen.getByText('Użytkownik')).toBeInTheDocument()
    expect(screen.getAllByText('Aktywny')).toHaveLength(2)
    expect(screen.getByRole('columnheader', { name: 'Ostatnie logowanie' })).toBeInTheDocument()
    expect(screen.getByRole('columnheader', { name: 'Utworzono' })).toBeInTheDocument()
    expect(
      screen.getByRole('heading', { level: 1, name: 'Użytkownicy' }),
    ).toBeInTheDocument()
    expect(screen.getAllByRole('heading', { level: 1 })).toHaveLength(1)
    expect(screen.getByRole('group', { name: 'Filtry' })).toBeInTheDocument()
    expect(screen.getByTestId('user-table')).toBeInTheDocument()
  })

  it('shows access denied to a normal user', async () => {
    server.use(meHandler('user'), usersHandler([makeUser()]))

    renderPage()

    expect(await screen.findByTestId('access-denied')).toHaveTextContent(
      'Brak dostępu',
    )
    expect(screen.queryByText('anna')).not.toBeInTheDocument()
  })

  it('sends q and pagination to the users endpoint', async () => {
    const users = Array.from({ length: USER_PAGE_SIZE }, (_, index) =>
      makeUser({ id: `user-${index}`, username: `user-${index}` }),
    )
    server.use(usersHandler(users, 25))

    const user = userEvent.setup()
    renderPage()

    await screen.findByText('user-0')
    await waitFor(() => {
      const last = requests.at(-1)
      expect(last?.searchParams.get('limit')).toBe(String(USER_PAGE_SIZE))
      expect(last?.searchParams.get('offset')).toBe('0')
      expect(last?.searchParams.get('q')).toBeNull()
    })

    await user.type(
      screen.getByRole('searchbox', { name: 'Szukaj użytkownika' }),
      'ali',
    )

    await waitFor(() => {
      const last = requests.at(-1)
      expect(last?.searchParams.get('q')).toBe('ali')
      expect(last?.searchParams.get('offset')).toBe('0')
    })

    await user.click(screen.getByRole('button', { name: 'Następna strona' }))

    await waitFor(() => {
      const last = requests.at(-1)
      expect(last?.searchParams.get('q')).toBe('ali')
      expect(last?.searchParams.get('offset')).toBe(String(USER_PAGE_SIZE))
      expect(last?.searchParams.get('limit')).toBe(String(USER_PAGE_SIZE))
    })
  })

  it('creates a user with username, password and role, then refreshes the list', async () => {
    let getCount = 0
    let posted: unknown = null

    server.use(
      http.get('/api/v1/admin/users', () => {
        getCount += 1
        return HttpResponse.json({ users: [makeUser()], total: 1 })
      }),
      http.post('/api/v1/admin/users', async ({ request }) => {
        posted = await request.json()
        return HttpResponse.json(
          { user: makeUser({ id: 'user-2', username: 'nowy', role: 'user' }) },
          { status: 201 },
        )
      }),
    )

    const user = userEvent.setup()
    renderPage()
    await screen.findByText('anna')
    const initialGets = getCount

    await user.click(screen.getByRole('button', { name: 'Nowy użytkownik' }))
    await user.type(screen.getByLabelText('Nazwa użytkownika'), 'nowy')
    await user.type(screen.getByLabelText('Hasło'), 'tajne-haslo')
    await chooseRole(user, 'Administrator')
    await user.click(
      screen.getByRole('button', { name: 'Utwórz użytkownika' }),
    )

    await waitFor(() => {
      expect(posted).toEqual({
        username: 'nowy',
        password: 'tajne-haslo',
        role: 'admin',
      })
    })
    await waitFor(() => expect(getCount).toBeGreaterThan(initialGets))
    await waitFor(() => {
      expect(screen.queryByRole('dialog')).not.toBeInTheDocument()
    })
  })

  it('patches a role change for a user', async () => {
    let patched: { id: string; body: unknown } | null = null

    server.use(
      usersHandler([
        makeUser({ id: 'user-2', username: 'bob', role: 'user' }),
      ]),
      http.patch('/api/v1/admin/users/:id', async ({ request, params }) => {
        patched = {
          id: String(params.id),
          body: await request.json(),
        }
        return HttpResponse.json({
          user: makeUser({ id: 'user-2', username: 'bob', role: 'admin' }),
        })
      }),
    )

    const user = userEvent.setup()
    renderPage()
    await screen.findByText('bob')

    await openUserAction(user, 'bob', 'Edytuj')
    await chooseRole(user, 'Administrator')
    await user.click(screen.getByRole('button', { name: 'Zapisz zmiany' }))

    await waitFor(() => {
      expect(patched).toEqual({
        id: 'user-2',
        body: { role: 'admin', is_active: true },
      })
    })
  })

  it('asks for confirmation before deactivating a user', async () => {
    let patchCount = 0
    let patched: unknown = null

    server.use(
      usersHandler([
        makeUser({ id: 'user-2', username: 'bob', role: 'user' }),
      ]),
      http.patch('/api/v1/admin/users/:id', async ({ request }) => {
        patchCount += 1
        patched = await request.json()
        return HttpResponse.json({
          user: makeUser({
            id: 'user-2',
            username: 'bob',
            role: 'user',
            is_active: false,
          }),
        })
      }),
    )

    const user = userEvent.setup()
    renderPage()
    await screen.findByText('bob')

    await openUserAction(user, 'bob', 'Edytuj')
    const active = screen.getByLabelText('Konto aktywne')
    expect(active).toBeChecked()

    await user.click(active)
    await user.click(screen.getByRole('button', { name: 'Zapisz zmiany' }))

    expect(
      await screen.findByText(/Czy na pewno zdezaktywować konto bob/),
    ).toBeInTheDocument()
    expect(patchCount).toBe(0)

    const confirmation = screen.getByRole('dialog', {
      name: 'Potwierdź dezaktywację',
    })
    expect(confirmation).toHaveAttribute('aria-modal', 'true')
    expect(screen.getAllByRole('dialog')).toHaveLength(1)
    expect(screen.queryByRole('alertdialog')).not.toBeInTheDocument()
    expect(
      within(confirmation).getByText(/Czy na pewno zdezaktywować konto bob/),
    ).toBeInTheDocument()
    await waitFor(() => {
      expect(
        within(confirmation).getByRole('button', { name: 'Anuluj' }),
      ).toHaveFocus()
    })
    expect(
      within(confirmation).getByRole('button', { name: 'Dezaktywuj' }),
    ).toHaveAttribute('data-variant', 'destructive')

    await user.click(
      within(confirmation).getByRole('button', { name: 'Dezaktywuj' }),
    )

    await waitFor(() => {
      expect(patched).toEqual({ role: 'user', is_active: false })
    })
  })

  it('cancelling deactivation keeps the edit dialog open and does not patch', async () => {
    let patchCount = 0

    server.use(
      usersHandler([
        makeUser({ id: 'user-2', username: 'bob', role: 'user' }),
      ]),
      http.patch('/api/v1/admin/users/:id', () => {
        patchCount += 1
        return HttpResponse.json({
          user: makeUser({
            id: 'user-2',
            username: 'bob',
            role: 'user',
            is_active: false,
          }),
        })
      }),
    )

    const user = userEvent.setup()
    renderPage()
    await screen.findByText('bob')

    await openUserAction(user, 'bob', 'Edytuj')
    const active = screen.getByLabelText('Konto aktywne')
    await user.click(active)
    const submit = screen.getByRole('button', { name: 'Zapisz zmiany' })
    await user.click(submit)

    const confirmation = await screen.findByRole('dialog', {
      name: 'Potwierdź dezaktywację',
    })
    await user.click(
      within(confirmation).getByRole('button', { name: 'Anuluj' }),
    )

    expect(patchCount).toBe(0)
    expect(
      screen.getByRole('dialog', { name: 'Edytuj użytkownika' }),
    ).toBeInTheDocument()
    expect(screen.queryByText(/Czy na pewno zdezaktywować/)).not.toBeInTheDocument()
    expect(screen.getByLabelText('Konto aktywne')).not.toBeChecked()
    await waitFor(() => {
      expect(screen.getByRole('button', { name: 'Zapisz zmiany' })).toHaveFocus()
    })
  })

  it('generates a 24-byte hex password, shows it once, and patches the user', async () => {
    let patched: unknown = null
    const randomSpy = vi.spyOn(crypto, 'getRandomValues')

    server.use(
      usersHandler([
        makeUser({ id: 'user-2', username: 'bob', role: 'user' }),
      ]),
      http.patch('/api/v1/admin/users/:id', async ({ request }) => {
        patched = await request.json()
        return HttpResponse.json({
          user: makeUser({ id: 'user-2', username: 'bob', role: 'user' }),
        })
      }),
    )

    const user = userEvent.setup()
    renderPage()
    await screen.findByText('bob')

    await openUserAction(user, 'bob', 'Zresetuj hasło')

    const field = (await screen.findByLabelText('Nowe hasło')) as HTMLInputElement
    expect(
      within(screen.getByRole('dialog')).getByText(/Konto bob/),
    ).toBeInTheDocument()
    const password = field.value
    expect(password).toMatch(/^[0-9a-f]{48}$/)
    expect(randomSpy).toHaveBeenCalled()
    expect(
      (randomSpy.mock.calls[0]?.[0] as Uint8Array | undefined)?.byteLength,
    ).toBe(24)

    const writeText = vi.fn().mockResolvedValue(undefined)
    Object.defineProperty(navigator, 'clipboard', {
      configurable: true,
      value: { writeText },
    })

    await user.click(screen.getByRole('button', { name: 'Kopiuj hasło' }))
    await waitFor(() => expect(writeText).toHaveBeenCalledWith(password))

    await user.click(screen.getByRole('button', { name: 'Zresetuj hasło' }))

    await waitFor(() => {
      expect(patched).toEqual({ password })
    })
    await waitFor(() => {
      expect(screen.queryByRole('dialog')).not.toBeInTheDocument()
    })
    expect(screen.queryByDisplayValue(password)).not.toBeInTheDocument()

    await openUserAction(user, 'bob', 'Zresetuj hasło')
    const next = (await screen.findByLabelText('Nowe hasło')) as HTMLInputElement
    expect(next.value).toMatch(/^[0-9a-f]{48}$/)
    expect(next.value).not.toBe(password)
  })

  it('renders an explicit reset password without generating one in render', () => {
    const randomSpy = vi.spyOn(crypto, 'getRandomValues')

    renderWithProviders(
      <UserDialog
        open
        mode="reset"
        user={makeUser({ username: 'bob' })}
        generatedPassword="deadbeef"
        onOpenChange={vi.fn()}
      />,
    )

    expect(screen.getByLabelText('Nowe hasło')).toHaveValue('deadbeef')
    expect(randomSpy).not.toHaveBeenCalled()
  })

  it('generates the reset password once and keeps it stable across rerenders', async () => {
    let patched: unknown = null
    const randomSpy = vi.spyOn(crypto, 'getRandomValues')

    server.use(
      usersHandler([
        makeUser({ id: 'user-2', username: 'bob', role: 'user' }),
      ]),
      http.patch('/api/v1/admin/users/:id', async ({ request }) => {
        patched = await request.json()
        return HttpResponse.json({
          user: makeUser({ id: 'user-2', username: 'bob', role: 'user' }),
        })
      }),
    )

    const user = userEvent.setup()
    const { rerender } = renderWithProviders(
      <StrictMode>
        <AdminUsersPage />
      </StrictMode>,
      { route: '/admin/users' },
    )
    await screen.findByText('bob')
    const callsBeforeOpen = randomSpy.mock.calls.length

    await openUserAction(user, 'bob', 'Zresetuj hasło')

    const field = (await screen.findByLabelText('Nowe hasło')) as HTMLInputElement
    const password = field.value
    expect(password).toMatch(/^[0-9a-f]{48}$/)
    // Generation belongs to the event that opens the dialog, not to a render
    // that StrictMode may replay.
    expect(randomSpy.mock.calls.length).toBe(callsBeforeOpen + 1)

    rerender(
      <StrictMode>
        <AdminUsersPage />
      </StrictMode>,
    )
    expect(screen.getByLabelText('Nowe hasło')).toHaveValue(password)
    expect(randomSpy.mock.calls.length).toBe(callsBeforeOpen + 1)

    await user.click(screen.getByRole('button', { name: 'Zresetuj hasło' }))

    await waitFor(() => expect(patched).toEqual({ password }))
  })

  it.each([
    {
      name: 'deactivation',
      message: 'cannot deactivate your own account',
      apply: async (user: ReturnType<typeof userEvent.setup>) => {
        await user.click(screen.getByLabelText('Konto aktywne'))
        await user.click(
          screen.getByRole('button', { name: 'Zapisz zmiany' }),
        )
        await user.click(
          await screen.findByRole('button', { name: 'Dezaktywuj' }),
        )
      },
    },
    {
      name: 'demotion',
      message: 'cannot demote your own account',
      apply: async (user: ReturnType<typeof userEvent.setup>) => {
        await chooseRole(user, 'Użytkownik')
        await user.click(
          screen.getByRole('button', { name: 'Zapisz zmiany' }),
        )
      },
    },
  ])(
    'maps the self-$name API error to Polish and keeps the dialog open',
    async ({ message, apply }) => {
      server.use(
        usersHandler([makeUser()]),
        http.patch('/api/v1/admin/users/:id', () =>
          HttpResponse.json(
            { error: { code: 'unprocessable', message } },
            { status: 422 },
          ),
        ),
      )

      const user = userEvent.setup()
      renderPage()
      await screen.findByText('anna')

      await openUserAction(user, 'anna', 'Edytuj')
      await apply(user)

      const alert = await screen.findByRole('alert')
      expect(alert).toHaveTextContent(
        'Nieprawidłowe dane. Popraw zaznaczone pola.',
      )
      expect(alert).not.toHaveTextContent(message)
      expect(screen.queryByText(message)).not.toBeInTheDocument()
      expect(screen.getByRole('dialog')).toBeInTheDocument()
    },
  )

  it('maps the duplicate username conflict to Polish without raw backend text', async () => {
    server.use(
      usersHandler([makeUser()]),
      http.post('/api/v1/admin/users', () =>
        HttpResponse.json(
          { error: { code: 'conflict', message: 'username already exists' } },
          { status: 409 },
        ),
      ),
    )

    const user = userEvent.setup()
    renderPage()
    await screen.findByText('anna')

    await user.click(screen.getByRole('button', { name: 'Nowy użytkownik' }))
    await user.type(screen.getByLabelText('Nazwa użytkownika'), 'anna')
    await user.type(screen.getByLabelText('Hasło'), 'tajne-haslo')
    await user.click(
      screen.getByRole('button', { name: 'Utwórz użytkownika' }),
    )

    const alert = await screen.findByRole('alert')
    expect(alert).toHaveTextContent(
      'Operacja nie może zostać wykonana z powodu konfliktu danych.',
    )
    expect(alert).not.toHaveTextContent('username already exists')
    expect(screen.getByRole('dialog')).toBeInTheDocument()
  })

  it('validates create fields, links errors, and focuses the first invalid field', async () => {
    server.use(usersHandler([makeUser()]))
    const user = userEvent.setup()
    renderPage()
    await screen.findByText('anna')

    await user.click(screen.getByRole('button', { name: 'Nowy użytkownik' }))
    await user.click(
      screen.getByRole('button', { name: 'Utwórz użytkownika' }),
    )

    const username = screen.getByLabelText('Nazwa użytkownika')
    const password = screen.getByLabelText('Hasło')
    expect(username).toHaveAttribute('required')
    expect(username).toHaveAttribute('aria-required', 'true')
    expect(password).toHaveAttribute('required')
    expect(password).toHaveAttribute('aria-required', 'true')
    expect(username).toHaveAttribute('aria-invalid', 'true')
    expect(username).toHaveAttribute('aria-describedby', 'user-username-error')
    expect(password).toHaveAttribute('aria-invalid', 'true')
    expect(password).toHaveAttribute('aria-describedby', 'user-password-error')
    expect(screen.getByText('Nazwa użytkownika jest wymagana.')).toBeInTheDocument()
    expect(screen.getByText('Hasło jest wymagane.')).toBeInTheDocument()
    await waitFor(() => {
      expect(username).toHaveFocus()
    })

    await user.type(username, 'nowy')
    await user.click(
      screen.getByRole('button', { name: 'Utwórz użytkownika' }),
    )
    await waitFor(() => {
      expect(password).toHaveFocus()
    })
    expect(username).not.toHaveAttribute('aria-invalid', 'true')
  })

  it('submits the create form with Enter', async () => {
    let posted: unknown = null

    server.use(
      usersHandler([makeUser()]),
      http.post('/api/v1/admin/users', async ({ request }) => {
        posted = await request.json()
        return HttpResponse.json(
          { user: makeUser({ id: 'user-2', username: 'nowy', role: 'user' }) },
          { status: 201 },
        )
      }),
    )

    const user = userEvent.setup()
    renderPage()
    await screen.findByText('anna')

    await user.click(screen.getByRole('button', { name: 'Nowy użytkownik' }))
    await user.type(screen.getByLabelText('Nazwa użytkownika'), 'nowy')
    await user.type(screen.getByLabelText('Hasło'), 'tajne-haslo')
    await user.keyboard('{Enter}')

    await waitFor(() => {
      expect(posted).toEqual({
        username: 'nowy',
        password: 'tajne-haslo',
        role: 'user',
      })
    })
  })

  it('shows reset password API failures as mapped Polish field errors', async () => {
    server.use(
      usersHandler([
        makeUser({ id: 'user-2', username: 'bob', role: 'user' }),
      ]),
      http.patch('/api/v1/admin/users/:id', () =>
        HttpResponse.json(
          {
            error: {
              code: 'internal_error',
              message: 'reset backend exploded',
            },
          },
          { status: 500 },
        ),
      ),
    )

    const user = userEvent.setup()
    renderPage()
    await screen.findByText('bob')

    await openUserAction(user, 'bob', 'Zresetuj hasło')
    const field = await screen.findByLabelText('Nowe hasło')
    await user.click(screen.getByRole('button', { name: 'Zresetuj hasło' }))

    const alert = await screen.findByRole('alert')
    expect(alert).toHaveTextContent(
      'Wystąpił błąd serwera. Spróbuj ponownie później.',
    )
    expect(screen.queryByText('reset backend exploded')).not.toBeInTheDocument()
    expect(field).toHaveAttribute('aria-invalid', 'true')
    expect(field).toHaveAttribute('aria-describedby', 'reset-password-error')
    await waitFor(() => {
      expect(field).toHaveFocus()
    })
    expect(screen.getByRole('dialog')).toBeInTheDocument()
  })

  it('renders users as mobile cards with touch-friendly actions', async () => {
    installMobileMatchMedia()
    server.use(
      usersHandler([
        makeUser(),
        makeUser({ id: 'user-2', username: 'bob', role: 'user' }),
      ]),
    )

    const user = userEvent.setup()
    renderPage()

    expect(await screen.findByText('anna')).toBeInTheDocument()
    const table = screen.getByTestId('user-table')
    expect(
      table.querySelector('[data-slot="data-table"]'),
    ).toHaveAttribute('data-mode', 'cards')
    expect(
      screen.queryByRole('table', { name: 'Użytkownicy' }),
    ).not.toBeInTheDocument()

    const list = screen.getByRole('list', { name: 'Użytkownicy' })
    expect(within(list).getByText('anna')).toBeInTheDocument()
    expect(within(list).getByText('Administrator')).toBeInTheDocument()
    expect(within(list).getAllByText('Aktywny')).toHaveLength(2)

    const trigger = within(list).getByRole('button', {
      name: 'Akcje dla anna',
    })
    expect(trigger).toHaveClass(
      'pointer-coarse:min-h-11',
      'pointer-coarse:min-w-11',
    )
    await user.click(trigger)
    const menuItem = await screen.findByRole('menuitem', { name: 'Edytuj' })
    expect(menuItem).toHaveClass(
      'pointer-coarse:min-h-11',
      'pointer-coarse:min-w-11',
    )
  })

  it('renders Polish role and status labels and keeps unknown role codes secondary', async () => {
    server.use(
      usersHandler([
        makeUser({ id: 'user-1', username: 'anna', role: 'admin' }),
        makeUser({
          id: 'user-2',
          username: 'bob',
          role: 'user',
          is_active: false,
        }),
        makeUser({
          id: 'user-3',
          username: 'cara',
          role: 'auditor' as unknown as Role,
        }),
      ]),
    )

    renderPage()

    expect(await screen.findByText('anna')).toBeInTheDocument()
    expect(screen.getByText('Administrator')).toBeInTheDocument()
    expect(screen.getByText('Użytkownik')).toBeInTheDocument()
    expect(screen.getAllByText('Aktywny')).toHaveLength(2)
    expect(screen.getByText('Nieaktywny')).toBeInTheDocument()
    expect(screen.getByText('Nieznana wartość')).toBeInTheDocument()
    const rawRole = screen.getByText('auditor')
    expect(rawRole).toHaveClass('text-muted-foreground')
  })

  it('restores search and page from the URL, resets page on search, and follows back navigation', async () => {
    const user = userEvent.setup()
    server.use(usersHandler([makeUser()], 45))

    const first = renderPage('/admin/users?q=ali&page=2')
    const searchbox = await screen.findByRole('searchbox', {
      name: 'Szukaj użytkownika',
    })
    expect(searchbox).toHaveValue('ali')
    expect(await screen.findByText('anna')).toBeInTheDocument()
    await waitFor(() => {
      const last = requests.at(-1)
      expect(last?.searchParams.get('q')).toBe('ali')
      expect(last?.searchParams.get('offset')).toBe('20')
      expect(last?.searchParams.get('limit')).toBe(String(USER_PAGE_SIZE))
    })
    expect(await screen.findByText('Strona 2 z 3')).toBeInTheDocument()

    const address = `${first.router.state.location.pathname}${first.router.state.location.search}`
    first.unmount()
    requests.length = 0

    const { router } = renderPage(address)
    expect(
      await screen.findByRole('searchbox', { name: 'Szukaj użytkownika' }),
    ).toHaveValue('ali')
    await waitFor(() => {
      const last = requests.at(-1)
      expect(last?.searchParams.get('q')).toBe('ali')
      expect(last?.searchParams.get('offset')).toBe('20')
    })

    const restoredSearch = screen.getByRole('searchbox', {
      name: 'Szukaj użytkownika',
    })
    await user.clear(restoredSearch)
    await user.type(restoredSearch, 'bob')

    await waitFor(() => {
      expect(router.state.location.search).toBe('?q=bob')
    })
    await waitFor(() => {
      const last = requests.at(-1)
      expect(last?.searchParams.get('q')).toBe('bob')
      expect(last?.searchParams.get('offset')).toBe('0')
    })

    await act(async () => {
      await router.navigate(-1)
    })

    await waitFor(() => {
      expect(router.state.location.search).toBe('?q=ali&page=2')
    })
    await waitFor(() => {
      expect(
        screen.getByRole('searchbox', { name: 'Szukaj użytkownika' }),
      ).toHaveValue('ali')
      const last = requests.at(-1)
      expect(last?.searchParams.get('q')).toBe('ali')
      expect(last?.searchParams.get('offset')).toBe('20')
    })
  })

  it('keeps spaces while typing and debounces the trimmed URL query', async () => {
    server.use(usersHandler([makeUser()]))
    const { router } = renderPage()
    await screen.findByText('anna')
    const requestCount = requests.length
    const searchbox = screen.getByRole('searchbox', {
      name: 'Szukaj użytkownika',
    })

    fireEvent.change(searchbox, { target: { value: 'anna ' } })

    expect(searchbox).toHaveValue('anna ')
    expect(router.state.location.search).toBe('')
    expect(requests.length).toBe(requestCount)

    await waitFor(() => {
      expect(router.state.location.search).toBe('?q=anna')
    })
    await waitFor(() => {
      expect(requests.at(-1)?.searchParams.get('q')).toBe('anna')
      expect(requests.at(-1)?.searchParams.get('offset')).toBe('0')
    })
    expect(searchbox).toHaveValue('anna ')
  })

  it('keeps a pending search draft when a sibling page change commits first', async () => {
    server.use(usersHandler([makeUser()], 45))
    const { router } = renderPage('/admin/users?q=ali')

    const searchbox = await screen.findByRole('searchbox', {
      name: 'Szukaj użytkownika',
    })
    expect(searchbox).toHaveValue('ali')
    expect(await screen.findByText('Strona 1 z 3')).toBeInTheDocument()
    expect(
      screen.getByRole('button', { name: 'Następna strona' }),
    ).toBeEnabled()

    vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] })
    try {
      fireEvent.change(searchbox, { target: { value: 'bob ' } })
      expect(searchbox).toHaveValue('bob ')

      await act(async () => {
        fireEvent.click(
          screen.getByRole('button', { name: 'Następna strona' }),
        )
      })

      expect(router.state.location.search).toBe('?q=ali&page=2')
      expect(searchbox).toHaveValue('bob ')

      await act(async () => {
        await vi.advanceTimersByTimeAsync(300)
      })

      expect(searchbox).toHaveValue('bob ')
      expect(router.state.location.search).toBe('?q=bob')
      expect(
        requests.some((url) => url.searchParams.get('q') === 'bob'),
      ).toBe(true)
    } finally {
      vi.useRealTimers()
    }
  })

  it('cancels a pending search debounce when Back changes only sibling params', async () => {
    server.use(usersHandler([makeUser()], 45))
    const { router } = renderPage('/admin/users?q=ali')

    const searchbox = await screen.findByRole('searchbox', {
      name: 'Szukaj użytkownika',
    })
    expect(searchbox).toHaveValue('ali')
    await screen.findByText('anna')
    await screen.findByText('Strona 1 z 3')

    await act(async () => {
      await router.navigate('/admin/users?q=ali&page=2')
    })
    expect(router.state.location.search).toBe('?q=ali&page=2')
    await screen.findByText('Strona 2 z 3')

    vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] })
    try {
      fireEvent.change(searchbox, { target: { value: 'bob' } })
      expect(searchbox).toHaveValue('bob')

      await act(async () => {
        await router.navigate(-1)
      })

      expect(router.state.location.search).toBe('?q=ali')
      expect(searchbox).toHaveValue('ali')

      await act(async () => {
        await vi.advanceTimersByTimeAsync(300)
      })

      expect(searchbox).toHaveValue('ali')
      expect(router.state.location.search).toBe('?q=ali')
      expect(
        requests.some((url) => url.searchParams.get('q') === 'bob'),
      ).toBe(false)
      expect(requests.at(-1)?.searchParams.get('q')).toBe('ali')
    } finally {
      vi.useRealTimers()
    }
  })

  it('drops invalid params and canonicalizes defaults with replace', async () => {
    server.use(usersHandler([makeUser()]))
    const { router } = renderPage('/admin/users?q=%20&page=0&extra=1')

    expect(await screen.findByText('anna')).toBeInTheDocument()
    await waitFor(() => {
      expect(router.state.location.search).toBe('')
    })
    expect(
      screen.getByRole('searchbox', { name: 'Szukaj użytkownika' }),
    ).toHaveValue('')
    await waitFor(() => {
      const last = requests.at(-1)
      expect(last?.searchParams.get('q')).toBeNull()
      expect(last?.searchParams.get('offset')).toBe('0')
    })
  })

  it('shows an exclusive Polish error state with retry and hides empty or table content', async () => {
    let calls = 0

    server.use(
      http.get('/api/v1/admin/users', () => {
        calls += 1
        if (calls === 1) {
          return HttpResponse.json(
            {
              error: {
                code: 'internal_error',
                message: 'users list exploded',
              },
            },
            { status: 500 },
          )
        }
        return HttpResponse.json({ users: [makeUser()], total: 1 })
      }),
    )

    const user = userEvent.setup()
    const { router } = renderPage()

    const alert = await screen.findByRole('alert')
    expect(alert).toHaveTextContent(
      'Wystąpił błąd serwera. Spróbuj ponownie później.',
    )
    expect(alert).not.toHaveTextContent('users list exploded')
    expect(screen.queryByTestId('user-table')).not.toBeInTheDocument()
    expect(screen.queryByText(/Brak użytkowników/)).not.toBeInTheDocument()
    expect(
      screen.queryByRole('navigation', { name: 'Paginacja' }),
    ).not.toBeInTheDocument()
    expect(router.state.location.search).toBe('')

    await user.click(
      within(alert).getByRole('button', { name: 'Spróbuj ponownie' }),
    )

    expect(await screen.findByText('anna')).toBeInTheDocument()
    expect(calls).toBe(2)
  })

  it('shows a Polish empty state without pagination when there are no users', async () => {
    server.use(usersHandler([], 0))
    renderPage()

    expect(
      await screen.findByText('Brak użytkowników do wyświetlenia.'),
    ).toBeInTheDocument()
    expect(screen.queryByTestId('user-table')).not.toBeInTheDocument()
    expect(
      screen.queryByRole('navigation', { name: 'Paginacja' }),
    ).not.toBeInTheDocument()
  })

  it('replaces an out-of-range page with the last valid page and shows its users', async () => {
    const allUsers = Array.from({ length: 45 }, (_, index) =>
      makeUser({ id: `user-${index}`, username: `user-${index}` }),
    )
    server.use(
      http.get('/api/v1/admin/users', ({ request }) => {
        const url = new URL(request.url)
        requests.push(url)
        const offset = Number(url.searchParams.get('offset') ?? 0)
        const limit = Number(url.searchParams.get('limit') ?? USER_PAGE_SIZE)
        return HttpResponse.json({
          users: allUsers.slice(offset, offset + limit),
          total: allUsers.length,
        })
      }),
    )

    const { router } = renderPage('/admin/users?q=ali&page=99')

    expect(await screen.findByText('user-40')).toBeInTheDocument()
    expect(router.state.location.search).toBe('?q=ali&page=3')
    expect(await screen.findByText('Strona 3 z 3')).toBeInTheDocument()
    expect(
      screen.queryByText('Brak użytkowników spełniających kryteria wyszukiwania.'),
    ).not.toBeInTheDocument()
    await waitFor(() => {
      expect(requests.map((url) => url.searchParams.get('offset'))).toEqual([
        String((99 - 1) * USER_PAGE_SIZE),
        String((3 - 1) * USER_PAGE_SIZE),
      ])
    })
    await new Promise((resolve) => setTimeout(resolve, 30))
    expect(requests).toHaveLength(2)

    await act(async () => {
      await router.navigate(-1)
    })
    await waitFor(() => {
      expect(router.state.location.search).toBe('?q=ali&page=3')
    })
  })

  it('keeps the URL and empty state when an out-of-range page has no results at all', async () => {
    server.use(usersHandler([], 0))
    const { router } = renderPage('/admin/users?q=nikt&page=4')

    expect(
      await screen.findByText(
        'Brak użytkowników spełniających kryteria wyszukiwania.',
      ),
    ).toBeInTheDocument()
    expect(router.state.location.search).toBe('?q=nikt&page=4')
    expect(
      screen.queryByRole('navigation', { name: 'Paginacja' }),
    ).not.toBeInTheDocument()
    await new Promise((resolve) => setTimeout(resolve, 30))
    expect(requests).toHaveLength(1)
    expect(router.state.location.search).toBe('?q=nikt&page=4')
  })

  it('clears active search and page with one history entry and restores them on Back', async () => {
    const user = userEvent.setup()
    server.use(usersHandler([makeUser()], 45))
    const { router } = renderPage('/admin/users?q=ali&page=2')

    await screen.findByText('anna')
    await waitFor(() => {
      expect(requests.at(-1)?.searchParams.get('offset')).toBe(
        String(USER_PAGE_SIZE),
      )
    })

    await user.click(screen.getByRole('button', { name: 'Wyczyść filtry' }))

    await waitFor(() => expect(router.state.location.search).toBe(''))
    expect(
      screen.getByRole('searchbox', { name: 'Szukaj użytkownika' }),
    ).toHaveValue('')
    await waitFor(() => {
      expect(requests.at(-1)?.searchParams.get('offset')).toBe('0')
    })

    await act(async () => {
      await router.navigate(-1)
    })

    await waitFor(() => {
      expect(router.state.location.search).toBe('?q=ali&page=2')
    })
    await waitFor(() => {
      expect(requests.at(-1)?.searchParams.get('offset')).toBe(
        String(USER_PAGE_SIZE),
      )
    })
  })

  it('does not push duplicate history when clearing a draft on a canonical empty URL', async () => {
    server.use(usersHandler([makeUser()], 45))
    const { router } = renderPage('/admin/users?q=ali')
    await screen.findByText('anna')

    fireEvent.click(screen.getByRole('button', { name: 'Wyczyść filtry' }))
    await waitFor(() => expect(router.state.location.search).toBe(''))

    const searchbox = screen.getByRole('searchbox', {
      name: 'Szukaj użytkownika',
    })
    fireEvent.change(searchbox, { target: { value: 'draft' } })
    fireEvent.click(screen.getByRole('button', { name: 'Wyczyść filtry' }))

    expect(searchbox).toHaveValue('')
    expect(router.state.location.search).toBe('')
    expect(
      screen.queryByRole('button', { name: 'Wyczyść filtry' }),
    ).not.toBeInTheDocument()

    await act(async () => {
      await router.navigate(-1)
    })

    await waitFor(() => {
      expect(router.state.location.search).toBe('?q=ali')
    })
  })

  it('returns focus to the create trigger when the dialog is opened by an unfocused click', async () => {
    server.use(usersHandler([makeUser()]))
    renderPage()
    await screen.findByText('anna')

    const trigger = screen.getByRole('button', { name: 'Nowy użytkownik' })
    fireEvent.click(trigger)
    const dialog = await screen.findByRole('dialog', {
      name: 'Nowy użytkownik',
    })
    fireEvent.click(within(dialog).getByRole('button', { name: 'Anuluj' }))

    await waitFor(() => {
      expect(screen.queryByRole('dialog')).not.toBeInTheDocument()
    })
    await waitFor(() => expect(trigger).toHaveFocus())
  })

  it('restores focus to the row action trigger after closing the edit dialog', async () => {
    const user = userEvent.setup()
    server.use(
      usersHandler([
        makeUser({ id: 'user-2', username: 'bob', role: 'user' }),
      ]),
    )
    renderPage()
    await screen.findByText('bob')

    const trigger = screen.getByRole('button', { name: 'Akcje dla bob' })
    await user.click(trigger)
    await user.click(await screen.findByRole('menuitem', { name: 'Edytuj' }))
    const dialog = await screen.findByRole('dialog', {
      name: 'Edytuj użytkownika',
    })
    await user.click(within(dialog).getByRole('button', { name: 'Anuluj' }))

    await waitFor(() => {
      expect(screen.queryByRole('dialog')).not.toBeInTheDocument()
    })
    await waitFor(() => expect(trigger).toHaveFocus())
  })
})

describe('UserDialog deactivation focus restoration', () => {
  it('focuses the edit submit button instead of body when deactivation is triggered from an unfocused button', async () => {
    renderWithProviders(
      <UserDialog
        open
        mode="edit"
        user={makeUser({ username: 'bob', role: 'user' })}
        onOpenChange={vi.fn()}
      />,
    )

    const active = screen.getByLabelText('Konto aktywne')
    if (document.activeElement instanceof HTMLElement) {
      document.activeElement.blur()
    }
    fireEvent.click(active)
    expect(active).not.toBeChecked()

    if (document.activeElement instanceof HTMLElement) {
      document.activeElement.blur()
    }
    expect(document.activeElement).toBe(document.body)
    fireEvent.click(screen.getByRole('button', { name: 'Zapisz zmiany' }))

    const confirmation = await screen.findByRole('dialog', {
      name: 'Potwierdź dezaktywację',
    })
    fireEvent.click(
      within(confirmation).getByRole('button', { name: 'Anuluj' }),
    )

    await waitFor(() => {
      expect(screen.getByRole('button', { name: 'Zapisz zmiany' })).toHaveFocus()
    })
    expect(document.activeElement).not.toBe(document.body)
  })

  it('rejects a connected non-focusable restore target and falls back to a meaningful control', async () => {
    const nonFocusable = document.createElement('div')
    document.body.appendChild(nonFocusable)

    try {
      const user = userEvent.setup()
      renderWithProviders(
        <StandaloneDialogHarness returnFocusTo={nonFocusable} />,
      )

      const dialog = await screen.findByRole('dialog', {
        name: 'Nowy użytkownik',
      })
      await user.click(within(dialog).getByRole('button', { name: 'Anuluj' }))

      await waitFor(() => {
        expect(screen.queryByRole('dialog')).not.toBeInTheDocument()
      })
      expect(screen.getByRole('button', { name: 'Akcja strony' })).toHaveFocus()
      expect(document.activeElement).not.toBe(nonFocusable)
      expect(document.activeElement).not.toBe(document.body)
    } finally {
      nonFocusable.remove()
    }
  })
})

function StandaloneDialogHarness({
  withMain = true,
  withControl = true,
  returnFocusTo = null,
  showDialog = true,
}: {
  withMain?: boolean
  withControl?: boolean
  returnFocusTo?: HTMLElement | null
  showDialog?: boolean
}) {
  const [open, setOpen] = useState(true)

  return (
    <>
      {withMain ? (
        <main data-testid="standalone-main">
          {withControl ? (
            <button type="button">Akcja strony</button>
          ) : (
            <p>Treść strony</p>
          )}
        </main>
      ) : withControl ? (
        <button type="button">Akcja strony</button>
      ) : null}
      {showDialog ? (
        <UserDialog
          open={open}
          mode="create"
          returnFocusTo={returnFocusTo}
          onOpenChange={setOpen}
        />
      ) : null}
    </>
  )
}

describe('UserDialog standalone focus restoration', () => {
  it('focuses a meaningful page control when there is no opener or trigger', async () => {
    const user = userEvent.setup()
    renderWithProviders(<StandaloneDialogHarness withMain={false} />)

    const dialog = await screen.findByRole('dialog', {
      name: 'Nowy użytkownik',
    })
    await user.click(within(dialog).getByRole('button', { name: 'Anuluj' }))

    await waitFor(() => {
      expect(screen.queryByRole('dialog')).not.toBeInTheDocument()
    })
    expect(screen.getByRole('button', { name: 'Akcja strony' })).toHaveFocus()
    expect(document.activeElement).not.toBe(document.body)
  })

  it('focuses the main landmark with a temporary tabindex when no control exists', async () => {
    const user = userEvent.setup()
    renderWithProviders(<StandaloneDialogHarness withControl={false} />)

    const dialog = await screen.findByRole('dialog', {
      name: 'Nowy użytkownik',
    })
    await user.click(within(dialog).getByRole('button', { name: 'Anuluj' }))

    await waitFor(() => {
      expect(screen.queryByRole('dialog')).not.toBeInTheDocument()
    })
    const main = screen.getByTestId('standalone-main')
    expect(main).toHaveFocus()
    expect(main).toHaveAttribute('tabindex', '-1')

    act(() => {
      main.blur()
    })
    expect(main).not.toHaveAttribute('tabindex')
  })

  it('removes the temporary main tabindex if the dialog unmounts while focused', async () => {
    const user = userEvent.setup()
    const view = renderWithProviders(
      <StandaloneDialogHarness withControl={false} />,
    )

    const dialog = await screen.findByRole('dialog', {
      name: 'Nowy użytkownik',
    })
    await user.click(within(dialog).getByRole('button', { name: 'Anuluj' }))

    await waitFor(() => {
      expect(screen.queryByRole('dialog')).not.toBeInTheDocument()
    })
    const main = screen.getByTestId('standalone-main')
    expect(main).toHaveFocus()
    expect(main).toHaveAttribute('tabindex', '-1')

    view.rerender(
      <StandaloneDialogHarness withControl={false} showDialog={false} />,
    )

    expect(screen.queryByRole('dialog')).not.toBeInTheDocument()
    expect(main).toBeInTheDocument()
    expect(main).toHaveFocus()
    expect(main).not.toHaveAttribute('tabindex')
  })

  it('focuses the dialog fallback anchor instead of body when the page is empty', async () => {
    const user = userEvent.setup()
    renderWithProviders(
      <StandaloneDialogHarness withMain={false} withControl={false} />,
    )

    const dialog = await screen.findByRole('dialog', {
      name: 'Nowy użytkownik',
    })
    await user.click(within(dialog).getByRole('button', { name: 'Anuluj' }))

    await waitFor(() => {
      expect(screen.queryByRole('dialog')).not.toBeInTheDocument()
    })
    expect(
      document.querySelector('[data-slot="user-dialog-focus-fallback"]'),
    ).toHaveFocus()
    expect(document.activeElement).not.toBe(document.body)
  })
})
