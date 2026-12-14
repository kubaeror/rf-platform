import { screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { http, HttpResponse } from 'msw'
import { StrictMode } from 'react'
import { Route, Routes } from 'react-router-dom'
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest'

import { RequireAdmin } from '@/features/auth/RequireAdmin'
import { RequireAuth } from '@/features/auth/RequireAuth'
import { AdminUsersPage } from '@/routes/AdminUsersPage'
import { server } from '@/test/msw'
import { renderWithProviders } from '@/test/render'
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
  vi.restoreAllMocks()
})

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

function renderPage() {
  return renderWithProviders(
    <Routes>
      <Route element={<RequireAuth />}>
        <Route element={<RequireAdmin />}>
          <Route path="*" element={<AdminUsersPage />} />
        </Route>
      </Route>
    </Routes>,
    { route: '/admin/users' },
  )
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

    const confirmation = screen.getByRole('alertdialog', {
      name: 'Potwierdź dezaktywację',
    })
    expect(confirmation).toHaveAttribute('aria-modal', 'true')
    expect(
      within(confirmation).getByText(/Czy na pewno zdezaktywować konto bob/),
    ).toBeInTheDocument()
    await waitFor(() => {
      expect(
        within(confirmation).getByRole('button', { name: 'Anuluj' }),
      ).toHaveFocus()
    })

    await user.click(screen.getByRole('button', { name: 'Dezaktywuj' }))

    await waitFor(() => {
      expect(patched).toEqual({ role: 'user', is_active: false })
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
    'shows the API error for self-$name',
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

      expect(await screen.findByRole('alert')).toHaveTextContent(message)
      expect(screen.getByRole('dialog')).toBeInTheDocument()
    },
  )

  it('shows the duplicate username conflict from the API', async () => {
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

    expect(await screen.findByRole('alert')).toHaveTextContent(
      'username already exists',
    )
    expect(screen.getByRole('dialog')).toBeInTheDocument()
  })
})
