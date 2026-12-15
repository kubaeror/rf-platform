import { screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { http, HttpResponse } from 'msw'
import { Route, Routes } from 'react-router-dom'
import { toast } from 'sonner'
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest'

import { RequireAdmin } from '@/features/auth/RequireAdmin'
import { RequireAuth } from '@/features/auth/RequireAuth'
import {
  WEB_SDR_URL_PRIVATE_MESSAGE,
  WEB_SDR_URL_SCHEME_MESSAGE,
  validateWebSdrUrl,
} from '@/features/admin/web-sdrs/useWebSdrs'
import { WebSdrsPage as AdminWebSdrsPage } from '@/features/admin/web-sdrs/WebSdrsPage'
import { server } from '@/test/msw'
import { renderWithProviders } from '@/test/render'
import type { AdminWebSdrSummary, Role } from '@/types/api'

vi.mock('sonner', () => ({
  toast: {
    success: vi.fn(),
    error: vi.fn(),
  },
}))

const requests: URL[] = []

beforeAll(() => {
  // Radix DropdownMenu and Dialog use pointer-capture and scroll APIs that
  // jsdom does not implement.
  Element.prototype.hasPointerCapture = () => false
  Element.prototype.setPointerCapture = () => {}
  Element.prototype.releasePointerCapture = () => {}
  Element.prototype.scrollIntoView = () => {}
})

beforeEach(() => {
  requests.length = 0
  vi.clearAllMocks()
})

afterEach(() => {
  vi.restoreAllMocks()
  vi.unstubAllGlobals()
})

function makeReceiver(
  overrides: Partial<AdminWebSdrSummary> = {},
): AdminWebSdrSummary {
  return {
    id: 'sdr-1',
    name: 'Warszawa WebSDR',
    url: 'https://sdr.example.test/',
    location: { lat: 52.2297, lon: 21.0122 },
    location_name: 'Warszawa',
    bands: '80m,40m',
    bands_hz: [[3_500_000, 4_000_000]],
    sdr_type: 'WEBSDR',
    status: 'ONLINE',
    users: 5,
    users_max: 20,
    ext_api: 0,
    source: 'MANUAL',
    attribution: 'WebSDR / operator',
    last_imported_at: null,
    health_fail_count: 0,
    last_error: null,
    notes: 'Operator SP5ABC',
    is_active: true,
    last_checked_at: '2026-11-01T12:00:00Z',
    last_online_at: '2026-11-01T11:55:00Z',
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

function receiversHandler(receivers: AdminWebSdrSummary[]) {
  return http.get('/api/v1/admin/web-sdrs', ({ request }) => {
    requests.push(new URL(request.url))

    return HttpResponse.json({ receivers })
  })
}

function renderPage(route = '/admin/web-sdrs') {
  return renderWithProviders(
    <Routes>
      <Route element={<RequireAuth />}>
        <Route element={<RequireAdmin />}>
          <Route path="*" element={<AdminWebSdrsPage />} />
        </Route>
      </Route>
    </Routes>,
    { route },
  )
}

function installMobileMatchMedia() {
  const mediaQuery = {
    matches: true,
    media: '(max-width: 767px)',
    onchange: null,
    addEventListener: vi.fn(),
    removeEventListener: vi.fn(),
    addListener: vi.fn(),
    removeListener: vi.fn(),
    dispatchEvent: vi.fn(() => false),
  }
  vi.stubGlobal('matchMedia', vi.fn(() => mediaQuery))
}

async function openAction(
  user: ReturnType<typeof userEvent.setup>,
  receiverName: string,
  action: string,
) {
  await user.click(
    screen.getByRole('button', { name: `Akcje dla ${receiverName}` }),
  )
  await user.click(await screen.findByRole('menuitem', { name: action }))
}

async function clearAndType(
  user: ReturnType<typeof userEvent.setup>,
  label: string,
  value: string,
) {
  const field = screen.getByLabelText(label)
  await user.clear(field)
  if (value) {
    await user.type(field, value)
  }
}

describe('validateWebSdrUrl', () => {
  it('rejects non-http schemes and private hosts', () => {
    expect(validateWebSdrUrl('ftp://example.test/')).toBe(
      WEB_SDR_URL_SCHEME_MESSAGE,
    )
    for (const url of [
      'http://127.0.0.1:8073/',
      'http://localhost:8073/',
      'http://10.0.0.1/',
      'http://192.168.1.20/',
      'http://169.254.169.254/',
      'http://[::1]/',
      'http://[fc00::1]/',
      'http://[::ffff:127.0.0.1]/',
    ]) {
      expect(validateWebSdrUrl(url), url).toBe(WEB_SDR_URL_PRIVATE_MESSAGE)
    }

    expect(validateWebSdrUrl('https://sdr.example.test/')).toBeNull()
    expect(validateWebSdrUrl('https://8.8.8.8/')).toBeNull()
  })
})

describe('AdminWebSdrsPage', () => {
  it('shows every receiver, including inactive ones, to an admin', async () => {
    server.use(
      receiversHandler([
        makeReceiver(),
        makeReceiver({
          id: 'sdr-2',
          name: 'Stary WebSDR',
          url: 'https://old.example.test/',
          location: null,
          location_name: null,
          bands: '40m',
          status: 'OFFLINE',
          users: null,
          notes: null,
          is_active: false,
          last_checked_at: null,
        }),
      ]),
    )

    renderPage()

    expect(
      await screen.findByRole('heading', { name: 'WebSDR' }),
    ).toBeInTheDocument()
    expect(
      screen.getByText(
        'Zarządzaj kuratorowaną listą odbiorników WebSDR. Odbiorniki są sprawdzane co 5 minut.',
      ),
    ).toBeInTheDocument()

    expect(await screen.findByTestId('web-sdrs-table')).toBeInTheDocument()

    for (const column of [
      'Nazwa',
      'URL',
      'Lokalizacja',
      'Pasma',
      'Status',
      'Ostatnie sprawdzenie',
      'Aktywny',
      'Akcje',
    ]) {
      expect(
        screen.getByRole('columnheader', { name: column }),
      ).toBeInTheDocument()
    }

    const rows = screen.getAllByTestId('web-sdr-row')
    expect(rows).toHaveLength(2)

    const active = rows[0]
    expect(within(active).getByText('Warszawa WebSDR')).toBeInTheDocument()
    const link = within(active).getByRole('link', {
      name: 'https://sdr.example.test/',
    })
    expect(link).toHaveAttribute('href', 'https://sdr.example.test/')
    expect(link).toHaveAttribute('rel', 'noopener noreferrer')
    expect(within(active).getByText('Warszawa')).toBeInTheDocument()
    expect(within(active).getByText('80m,40m')).toBeInTheDocument()
    expect(within(active).getByText('Online')).toBeInTheDocument()
    expect(within(active).getByText(/01\.11\.2026/)).toBeInTheDocument()
    expect(within(active).getByText('Aktywny')).toBeInTheDocument()

    const inactive = rows[1]
    expect(within(inactive).getByText('Stary WebSDR')).toBeInTheDocument()
    expect(within(inactive).getByText('Offline')).toBeInTheDocument()
    expect(within(inactive).getByText('Nieaktywny')).toBeInTheDocument()
    expect(within(inactive).getAllByText('—').length).toBeGreaterThan(0)

    expect(
      screen.getByRole('button', { name: 'Nowy odbiornik' }),
    ).toBeInTheDocument()
  })

  it('shows access denied to a normal user', async () => {
    server.use(meHandler('user'), receiversHandler([makeReceiver()]))

    renderPage()

    expect(await screen.findByTestId('access-denied')).toHaveTextContent(
      'Brak dostępu',
    )
    expect(screen.queryByTestId('web-sdrs-table')).not.toBeInTheDocument()
    expect(requests).toHaveLength(0)
  })

  it('validates the URL and creates a receiver', async () => {
    let posted: unknown = null
    let getCount = 0

    server.use(
      http.get('/api/v1/admin/web-sdrs', () => {
        getCount += 1
        return HttpResponse.json({ receivers: [makeReceiver()] })
      }),
      http.post('/api/v1/admin/web-sdrs', async ({ request }) => {
        posted = await request.json()
        return HttpResponse.json(
          makeReceiver({ id: 'sdr-new', name: 'Nowy WebSDR' }),
          { status: 201 },
        )
      }),
    )

    const user = userEvent.setup()
    renderPage()
    await screen.findByText('Warszawa WebSDR')
    const initialGets = getCount

    await user.click(screen.getByRole('button', { name: 'Nowy odbiornik' }))
    expect(
      await screen.findByRole('dialog', { name: 'Nowy odbiornik WebSDR' }),
    ).toBeInTheDocument()

    await user.type(screen.getByLabelText('Nazwa'), 'Nowy WebSDR')

    await clearAndType(user, 'URL', 'ftp://example.test/receiver')
    await user.click(screen.getByRole('button', { name: 'Utwórz odbiornik' }))
    expect(
      await screen.findByText(
        'Podaj poprawny adres URL zaczynający się od http:// lub https://.',
      ),
    ).toBeInTheDocument()
    expect(posted).toBeNull()

    await clearAndType(user, 'URL', 'http://127.0.0.1:8073/')
    await user.click(screen.getByRole('button', { name: 'Utwórz odbiornik' }))
    expect(
      await screen.findByText(
        'Adres URL nie może wskazywać na host lokalny ani prywatny.',
      ),
    ).toBeInTheDocument()
    expect(posted).toBeNull()

    await clearAndType(user, 'URL', 'https://sdr.example.test/')
    await user.type(screen.getByLabelText('Szerokość geograficzna'), '52.2')
    await user.type(screen.getByLabelText('Długość geograficzna'), '21.0')
    await user.type(screen.getByLabelText('Nazwa lokalizacji'), 'Warszawa')
    await user.type(screen.getByLabelText('Pasma'), '80m')
    await user.type(screen.getByLabelText('Notatki'), 'opis')
    await user.click(screen.getByRole('button', { name: 'Utwórz odbiornik' }))

    await waitFor(() => {
      expect(posted).toEqual({
        name: 'Nowy WebSDR',
        url: 'https://sdr.example.test/',
        lat: 52.2,
        lon: 21.0,
        location_name: 'Warszawa',
        bands: '80m',
        notes: 'opis',
      })
    })
    await waitFor(() => expect(getCount).toBeGreaterThan(initialGets))
    await waitFor(() => {
      expect(screen.queryByRole('dialog')).not.toBeInTheDocument()
    })
  })

  it('shows the API conflict message and keeps the dialog open for a duplicate URL', async () => {
    let posted = false

    server.use(
      receiversHandler([makeReceiver()]),
      http.post('/api/v1/admin/web-sdrs', async () => {
        posted = true

        return HttpResponse.json(
          {
            error: {
              code: 'conflict',
              message: 'a receiver with this URL already exists',
            },
          },
          { status: 409 },
        )
      }),
    )

    const user = userEvent.setup()
    renderPage()
    await screen.findByText('Warszawa WebSDR')

    await user.click(screen.getByRole('button', { name: 'Nowy odbiornik' }))
    expect(
      await screen.findByRole('dialog', { name: 'Nowy odbiornik WebSDR' }),
    ).toBeInTheDocument()

    await user.type(screen.getByLabelText('Nazwa'), 'Duplikat')
    await clearAndType(user, 'URL', 'https://sdr.example.test/')
    await user.click(screen.getByRole('button', { name: 'Utwórz odbiornik' }))

    const alert = await screen.findByRole('alert')
    expect(alert).toHaveTextContent(
      'Operacja nie może zostać wykonana z powodu konfliktu danych.',
    )
    expect(alert).not.toHaveTextContent(
      'a receiver with this URL already exists',
    )
    expect(posted).toBe(true)
    expect(
      screen.getByRole('dialog', { name: 'Nowy odbiornik WebSDR' }),
    ).toBeInTheDocument()
    expect(toast.success).not.toHaveBeenCalled()
  })

  it('edits a receiver with all fields and is_active', async () => {
    let patched: { id: string; body: unknown } | null = null

    server.use(
      receiversHandler([makeReceiver()]),
      http.patch(
        '/api/v1/admin/web-sdrs/:id',
        async ({ request, params }) => {
          patched = { id: String(params.id), body: await request.json() }
          return HttpResponse.json(
            makeReceiver({ name: 'Nowa nazwa', bands: '20m' }),
          )
        },
      ),
    )

    const user = userEvent.setup()
    renderPage()
    await screen.findByText('Warszawa WebSDR')

    await openAction(user, 'Warszawa WebSDR', 'Edytuj')
    expect(
      await screen.findByRole('dialog', {
        name: 'Edytuj odbiornik WebSDR',
      }),
    ).toBeInTheDocument()

    expect(screen.getByLabelText('Nazwa')).toHaveValue('Warszawa WebSDR')
    expect(screen.getByLabelText('URL')).toHaveValue(
      'https://sdr.example.test/',
    )
    expect(screen.getByLabelText('Odbiornik aktywny')).toBeChecked()

    await clearAndType(user, 'Nazwa', 'Nowa nazwa')
    await clearAndType(user, 'Pasma', '20m')
    await user.click(screen.getByRole('button', { name: 'Zapisz zmiany' }))

    await waitFor(() => {
      expect(patched).toEqual({
        id: 'sdr-1',
        body: {
          name: 'Nowa nazwa',
          url: 'https://sdr.example.test/',
          lat: 52.2297,
          lon: 21.0122,
          location_name: 'Warszawa',
          bands: '20m',
          notes: 'Operator SP5ABC',
          is_active: true,
        },
      })
    })
  })

  it('deactivates a receiver', async () => {
    let patched: unknown = null

    server.use(
      receiversHandler([makeReceiver()]),
      http.patch(
        '/api/v1/admin/web-sdrs/:id',
        async ({ request }) => {
          patched = await request.json()
          return HttpResponse.json(makeReceiver({ is_active: false }))
        },
      ),
    )

    const user = userEvent.setup()
    renderPage()
    await screen.findByText('Warszawa WebSDR')

    await openAction(user, 'Warszawa WebSDR', 'Dezaktywuj')

    await waitFor(() => {
      expect(patched).toEqual({ is_active: false })
    })
  })

  it('activates an inactive receiver', async () => {
    let patched: unknown = null
    let active = false

    server.use(
      http.get('/api/v1/admin/web-sdrs', () =>
        HttpResponse.json({
          receivers: [makeReceiver({ is_active: active })],
        }),
      ),
      http.patch(
        '/api/v1/admin/web-sdrs/:id',
        async ({ request }) => {
          patched = await request.json()
          active = true
          return HttpResponse.json(makeReceiver({ is_active: true }))
        },
      ),
    )

    const user = userEvent.setup()
    renderPage()
    await screen.findByText('Warszawa WebSDR')
    expect(screen.getByText('Nieaktywny')).toBeInTheDocument()

    await openAction(user, 'Warszawa WebSDR', 'Aktywuj')

    await waitFor(() => {
      expect(patched).toEqual({ is_active: true })
    })
    expect(
      await within(screen.getByTestId('web-sdr-row')).findByText('Aktywny'),
    ).toBeInTheDocument()
    expect(screen.queryByText('Nieaktywny')).not.toBeInTheDocument()
  })

  it('confirms before deleting a receiver', async () => {
    let deleteCount = 0
    let deletedUrl: string | null = null

    server.use(
      receiversHandler([makeReceiver()]),
      http.delete('/api/v1/admin/web-sdrs/:id', ({ request }) => {
        deleteCount += 1
        deletedUrl = request.url
        return new HttpResponse(null, { status: 204 })
      }),
    )

    const user = userEvent.setup()
    renderPage()
    await screen.findByText('Warszawa WebSDR')

    await openAction(user, 'Warszawa WebSDR', 'Usuń')

    const confirm = await screen.findByRole('alertdialog', {
      name: 'Usuń odbiornik WebSDR',
    })
    expect(confirm).toHaveTextContent(
      'Czy na pewno usunąć odbiornik Warszawa WebSDR? Tej operacji nie można cofnąć.',
    )
    expect(deleteCount).toBe(0)
    expect(
      within(confirm).getByRole('button', { name: 'Usuń odbiornik' }),
    ).toHaveAttribute('data-variant', 'destructive')

    await user.click(within(confirm).getByRole('button', { name: 'Anuluj' }))
    await waitFor(() => {
      expect(screen.queryByRole('alertdialog')).not.toBeInTheDocument()
    })
    expect(deleteCount).toBe(0)

    await openAction(user, 'Warszawa WebSDR', 'Usuń')
    const secondConfirm = await screen.findByRole('alertdialog', {
      name: 'Usuń odbiornik WebSDR',
    })
    await user.click(
      within(secondConfirm).getByRole('button', { name: 'Usuń odbiornik' }),
    )

    await waitFor(() => expect(deleteCount).toBe(1))
    expect(deletedUrl).toContain('/api/v1/admin/web-sdrs/sdr-1')
    await waitFor(() => {
      expect(screen.queryByRole('alertdialog')).not.toBeInTheDocument()
    })
  })

  it('shows a clear empty state', async () => {
    server.use(receiversHandler([]))

    renderPage()

    expect(
      await screen.findByText('Brak skonfigurowanych odbiorników WebSDR.'),
    ).toBeInTheDocument()
    expect(screen.queryByTestId('web-sdrs-table')).not.toBeInTheDocument()
  })

  it('shows an exclusive error with retry and hides the table or empty state', async () => {
    let calls = 0
    const user = userEvent.setup()
    server.use(
      http.get('/api/v1/admin/web-sdrs', () => {
        calls += 1
        if (calls === 1) {
          return HttpResponse.json(
            { error: { code: 'internal', message: 'baza niedostępna' } },
            { status: 500 },
          )
        }
        return HttpResponse.json({ receivers: [makeReceiver()] })
      }),
    )

    renderPage()

    const alert = await screen.findByRole('alert')
    expect(alert).toHaveTextContent(
      'Wystąpił błąd serwera. Spróbuj ponownie później.',
    )
    expect(alert).not.toHaveTextContent('baza niedostępna')
    expect(screen.queryByTestId('web-sdrs-table')).not.toBeInTheDocument()
    expect(
      screen.queryByText('Brak skonfigurowanych odbiorników WebSDR.'),
    ).not.toBeInTheDocument()

    await user.click(
      within(alert).getByRole('button', { name: 'Spróbuj ponownie' }),
    )

    expect(await screen.findByTestId('web-sdrs-table')).toBeInTheDocument()
    expect(calls).toBe(2)
  })

  it('validates WebSDR fields with linked errors, focuses the first invalid field and submits with Enter', async () => {
    let posted: unknown = null

    server.use(
      receiversHandler([makeReceiver()]),
      http.post('/api/v1/admin/web-sdrs', async ({ request }) => {
        posted = await request.json()
        return HttpResponse.json(makeReceiver(), { status: 201 })
      }),
    )

    const user = userEvent.setup()
    renderPage()
    await screen.findByText('Warszawa WebSDR')

    await user.click(screen.getByRole('button', { name: 'Nowy odbiornik' }))
    const dialog = await screen.findByRole('dialog', {
      name: 'Nowy odbiornik WebSDR',
    })
    await user.click(
      within(dialog).getByRole('button', { name: 'Utwórz odbiornik' }),
    )

    const name = within(dialog).getByLabelText('Nazwa')
    const url = within(dialog).getByLabelText('URL')
    expect(name).toHaveAttribute('aria-invalid', 'true')
    expect(name).toHaveAttribute('aria-describedby', 'web-sdr-name-error')
    expect(url).toHaveAttribute('aria-invalid', 'true')
    expect(url).toHaveAttribute('aria-describedby', 'web-sdr-url-error')
    await waitFor(() => expect(name).toHaveFocus())

    await user.type(name, 'Nowy WebSDR')
    await user.click(
      within(dialog).getByRole('button', { name: 'Utwórz odbiornik' }),
    )
    await waitFor(() => expect(url).toHaveFocus())
    expect(url).toHaveAttribute('aria-invalid', 'true')

    await user.type(url, 'https://sdr.example.test/')
    await user.type(
      within(dialog).getByLabelText('Szerokość geograficzna'),
      '52.2',
    )
    await user.type(
      within(dialog).getByLabelText('Długość geograficzna'),
      '21.0',
    )
    await user.keyboard('{Enter}')

    await waitFor(() => {
      expect(posted).toEqual({
        name: 'Nowy WebSDR',
        url: 'https://sdr.example.test/',
        lat: 52.2,
        lon: 21.0,
      })
    })
  })

  it('uses the shared dialog primitive for max-height, scrolling and sticky header/footer', async () => {
    server.use(receiversHandler([makeReceiver()]))
    const user = userEvent.setup()
    renderPage()
    await screen.findByText('Warszawa WebSDR')

    await user.click(screen.getByRole('button', { name: 'Nowy odbiornik' }))
    const dialog = await screen.findByRole('dialog', {
      name: 'Nowy odbiornik WebSDR',
    })

    expect(dialog).toHaveClass('max-h-[calc(100dvh-2rem)]')
    const body = dialog.querySelector('[data-slot="dialog-body"]')
    expect(body).toHaveClass('overflow-y-auto', 'min-h-0')
    expect(
      within(dialog)
        .getByText('Nowy odbiornik WebSDR')
        .closest('[data-slot="dialog-header"]'),
    ).toHaveClass('sticky', 'top-0', 'bg-popover')
    expect(
      within(dialog)
        .getByRole('button', { name: 'Utwórz odbiornik' })
        .closest('[data-slot="dialog-footer"]'),
    ).toHaveClass('sticky', 'bottom-0', 'bg-muted')
  })

  it('renders WebSDR receivers as mobile cards with Polish labels and touch-friendly actions', async () => {
    installMobileMatchMedia()
    server.use(receiversHandler([makeReceiver()]))
    const user = userEvent.setup()
    renderPage()

    const wrapper = await screen.findByTestId('web-sdrs-table')
    expect(
      wrapper.querySelector('[data-slot="data-table"]'),
    ).toHaveAttribute('data-mode', 'cards')
    expect(screen.queryByRole('table')).not.toBeInTheDocument()

    const card = await screen.findByTestId('web-sdr-row')
    expect(within(card).getByText('Warszawa WebSDR')).toBeInTheDocument()
    expect(within(card).getByText('Online')).toBeInTheDocument()
    expect(within(card).getByText('Aktywny')).toBeInTheDocument()
    expect(within(card).queryByText('ONLINE')).not.toBeInTheDocument()

    const trigger = within(card).getByRole('button', {
      name: 'Akcje dla Warszawa WebSDR',
    })
    expect(trigger).toHaveClass(
      'pointer-coarse:min-h-11',
      'pointer-coarse:min-w-11',
    )
    await user.click(trigger)
    const edit = await screen.findByRole('menuitem', { name: 'Edytuj' })
    expect(edit).toHaveClass('pointer-coarse:min-h-11', 'pointer-coarse:min-w-11')
  })
})
