import { act, fireEvent, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { http, HttpResponse } from 'msw'
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest'

import { ApiError } from '@/lib/api'
import { ManualImportsPage as AdminManualImportsPage } from '@/features/admin/manual-imports/ManualImportsPage'
import { server } from '@/test/msw'
import { renderApp, renderWithProviders } from '@/test/render'
import type { ManualImportSummary, SourceStatus } from '@/types/api'

const apiUploadMock = vi.hoisted(() => vi.fn())

vi.mock('@/lib/api', async (importOriginal) => {
  const actual = await importOriginal<typeof import('@/lib/api')>()
  return { ...actual, apiUpload: apiUploadMock }
})

const listRequests: URL[] = []
const uploadRequests: { url: URL; body: string }[] = []
const retryRequests: URL[] = []
const deleteRequests: URL[] = []

beforeAll(() => {
  Element.prototype.hasPointerCapture = () => false
  Element.prototype.setPointerCapture = () => {}
  Element.prototype.releasePointerCapture = () => {}
  Element.prototype.scrollIntoView = () => {}
})

beforeEach(() => {
  listRequests.length = 0
  uploadRequests.length = 0
  apiUploadMock.mockReset()
  retryRequests.length = 0
  deleteRequests.length = 0
})

afterEach(() => {
  vi.useRealTimers()
  vi.restoreAllMocks()
  vi.unstubAllGlobals()
  document.cookie = 'rf_csrf=; Max-Age=0; path=/'
})

function makeSource(overrides: Partial<SourceStatus> = {}): SourceStatus {
  return {
    key: 'REPEATERBOOK',
    name: 'RepeaterBook',
    category: 'EXTERNAL_STATIC',
    license: 'RepeaterBook terms',
    attribution: 'RepeaterBook',
    enabled: false,
    auth_mode: 'FREE_APPROVAL',
    key_free: true,
    api_key_env: null,
    terms_url: 'https://www.repeaterbook.com/',
    license_status: 'pending',
    privacy_review: null,
    data_freshness: 'MANUAL',
    refresh_interval_secs: null,
    daily_budget: null,
    bulk_source_url: null,
    stale_after_secs: null,
    confidence: 'UNKNOWN',
    acquisition_mode: 'SEMI_MANUAL',
    manual_file_types: ['csv', 'json', 'zip'],
    manual_max_bytes: 67_108_864,
    updated_at: '2026-12-02T10:00:00Z',
    last_success_at: null,
    last_attempt_at: null,
    last_error: null,
    stale: false,
    last_snapshot_key: null,
    budget_used_today: 0,
    budget_daily_limit: null,
    budget_next_allowed_at: null,
    ...overrides,
  }
}

function makeImport(
  overrides: Partial<ManualImportSummary> = {},
): ManualImportSummary {
  return {
    id: 1,
    source_key: 'REPEATERBOOK',
    filename: 'repeaters.csv',
    content_sha256:
      'abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789',
    bytes: 2048,
    content_type: 'text/csv',
    uploaded_by: '00000000-0000-0000-0000-000000000001',
    uploaded_by_username: 'admin',
    uploaded_at: '2026-12-02T10:00:00Z',
    status: 'UPLOADED',
    error: null,
    processed_at: null,
    license_confirmed: true,
    ...overrides,
  }
}

function sourcesHandler(
  sources: SourceStatus[] = [
    makeSource(),
    makeSource({
      key: 'KRRIT',
      name: 'KRRiT broadcast licences',
      acquisition_mode: 'MANUAL_ONLY',
      manual_file_types: ['pdf', 'zip'],
    }),
  ],
) {
  return http.get('/api/v1/admin/sources', () =>
    HttpResponse.json({ sources }),
  )
}

function importsHandler(getImports: () => ManualImportSummary[], total?: number) {
  return http.get('/api/v1/admin/manual-imports', ({ request }) => {
    listRequests.push(new URL(request.url))
    const imports = getImports()
    return HttpResponse.json({
      imports,
      total: total ?? imports.length,
    })
  })
}

function renderPage(route = '/admin/manual-imports') {
  return renderWithProviders(<AdminManualImportsPage />, { route })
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

async function openUploadDialog(user: ReturnType<typeof userEvent.setup>) {
  await user.click(await screen.findByRole('button', { name: 'Wgraj plik' }))
  return screen.findByTestId('manual-upload-dialog')
}

async function chooseOption(
  user: ReturnType<typeof userEvent.setup>,
  scope: HTMLElement,
  comboboxName: string,
  optionName: string,
) {
  await user.click(
    within(scope).getByRole('combobox', { name: comboboxName }),
  )
  await user.click(await screen.findByRole('option', { name: optionName }))
}

describe('AdminManualImportsPage', () => {
  it('lists imports with Polish status labels and checksum', async () => {
    server.use(
      sourcesHandler(),
      importsHandler(() => [
        makeImport(),
        makeImport({
          id: 2,
          source_key: 'KRRIT',
          filename: 'licences.pdf',
          content_sha256:
            '1234567890abcdef1234567890abcdef1234567890abcdef1234567890abcdef',
          status: 'FAILED',
          error: 'brak kolumn',
        }),
      ]),
    )

    renderPage()

    expect(
      await screen.findByTestId('admin-manual-imports-page'),
    ).toBeInTheDocument()
    const table = await screen.findByTestId('manual-imports-table')
    for (const header of [
      'Plik',
      'Status',
      'Źródło',
      'Rozmiar',
      'Suma kontrolna SHA-256',
      'Wgrane przez',
      'Data',
      'Akcje',
    ]) {
      expect(
        screen.getByRole('columnheader', { name: header }),
      ).toBeInTheDocument()
    }
    expect(within(table).getByText('repeaters.csv')).toBeInTheDocument()
    expect(within(table).getByText('W kolejce')).toBeInTheDocument()
    expect(within(table).getByText('abcdef012345')).toBeInTheDocument()
    expect(within(table).getByText('licences.pdf')).toBeInTheDocument()
    expect(within(table).getByText('Nieudany')).toBeInTheDocument()
    expect(within(table).queryByText('UPLOADED')).not.toBeInTheDocument()
    expect(within(table).queryByText('FAILED')).not.toBeInTheDocument()
    expect(within(table).getByText('RepeaterBook')).toBeInTheDocument()
    expect(within(table).getByText('KRRiT')).toBeInTheDocument()
  })

  it('filters by source and status', async () => {
    const user = userEvent.setup()
    server.use(sourcesHandler(), importsHandler(() => [makeImport()]))

    renderPage()
    await screen.findByText('repeaters.csv')

    await chooseOption(
      user,
      document.body,
      'Filtr źródła',
      'KRRiT',
    )

    await waitFor(() => {
      expect(listRequests.at(-1)?.searchParams.get('source')).toBe('KRRIT')
    })

    await chooseOption(user, document.body, 'Filtr statusu', 'Nieudany')

    await waitFor(() => {
      expect(listRequests.at(-1)?.searchParams.get('status')).toBe('FAILED')
    })
  })

  it('keeps an unknown deep-linked source filter visible with its raw key and query', async () => {
    const user = userEvent.setup()
    server.use(sourcesHandler(), importsHandler(() => []))

    renderPage('/admin/manual-imports?source=LEGACY_SOURCE')

    const filter = await screen.findByRole('combobox', {
      name: 'Filtr źródła',
    })
    await waitFor(() => {
      expect(listRequests.at(-1)?.searchParams.get('source')).toBe(
        'LEGACY_SOURCE',
      )
    })
    expect(within(filter).getByText('Nieznana wartość')).toBeInTheDocument()
    const rawCode = within(filter).getByText('LEGACY_SOURCE')
    expect(rawCode.tagName).toBe('CODE')

    await user.click(filter)
    const option = await screen.findByRole('option', {
      name: /LEGACY_SOURCE/,
    })
    expect(within(option).getByText('Nieznana wartość')).toBeInTheDocument()
    expect(within(option).getByText('LEGACY_SOURCE').tagName).toBe('CODE')
    await user.keyboard('{Escape}')
    await waitFor(() => {
      expect(listRequests.at(-1)?.searchParams.get('source')).toBe(
        'LEGACY_SOURCE',
      )
    })
  })

  it('uploads a file with license confirmation', async () => {
    const user = userEvent.setup()
    server.use(sourcesHandler(), importsHandler(() => []))
    apiUploadMock.mockResolvedValue(makeImport())

    renderPage()
    const dialog = await openUploadDialog(user)

    await chooseOption(user, dialog, 'Źródło importu', 'RepeaterBook')

    const file = new File(
      ['callsign,frequency\nSQ1ABC,145.500\n'],
      'repeaters.csv',
      { type: 'text/csv' },
    )
    await user.upload(within(dialog).getByLabelText('Plik importu'), file)
    await user.click(
      within(dialog).getByRole('checkbox', {
        name: 'Potwierdzam prawo do użycia pliku',
      }),
    )
    const submit = within(dialog).getByRole('button', { name: 'Wgraj' })
    expect(submit).toBeEnabled()
    await user.click(submit)

    await waitFor(() => {
      expect(apiUploadMock).toHaveBeenCalledTimes(1)
    })
    expect(apiUploadMock.mock.calls[0][0]).toBe(
      '/api/v1/admin/manual-imports/REPEATERBOOK/upload',
    )
    const form = apiUploadMock.mock.calls[0][1] as FormData
    expect(form.get('license_confirmed')).toBe('true')
    expect((form.get('file') as File).name).toBe('repeaters.csv')
  })

  it('offers retry and delete only for failed imports, with destructive confirmation', async () => {
    const user = userEvent.setup()
    server.use(
      sourcesHandler(),
      importsHandler(() => [
        makeImport(),
        makeImport({ id: 7, filename: 'failed.csv', status: 'FAILED' }),
      ]),
      http.post('/api/v1/admin/manual-imports/:id/retry', ({ request }) => {
        retryRequests.push(new URL(request.url))
        return HttpResponse.json(makeImport({ id: 7, status: 'UPLOADED' }))
      }),
      http.delete('/api/v1/admin/manual-imports/:id', ({ request }) => {
        deleteRequests.push(new URL(request.url))
        return new HttpResponse(null, { status: 204 })
      }),
    )

    renderPage()

    expect(
      screen.queryByRole('button', { name: 'Ponów import 1' }),
    ).not.toBeInTheDocument()
    expect(
      await screen.findByRole('button', { name: 'Ponów import 7' }),
    ).toBeInTheDocument()

    await user.click(screen.getByRole('button', { name: 'Ponów import 7' }))
    await waitFor(() => {
      expect(retryRequests[0]?.pathname).toBe(
        '/api/v1/admin/manual-imports/7/retry',
      )
    })

    await user.click(screen.getByRole('button', { name: 'Usuń import 7' }))
    let confirm = await screen.findByTestId('manual-delete-confirm')
    expect(
      screen.getByRole('alertdialog', { name: 'Usunąć import?' }),
    ).toBeInTheDocument()
    expect(
      within(confirm).getByRole('button', { name: 'Usuń import' }),
    ).toHaveAttribute('data-variant', 'destructive')

    await user.click(within(confirm).getByRole('button', { name: 'Anuluj' }))
    await waitFor(() => {
      expect(
        screen.queryByTestId('manual-delete-confirm'),
      ).not.toBeInTheDocument()
    })
    expect(deleteRequests).toHaveLength(0)

    await user.click(screen.getByRole('button', { name: 'Usuń import 7' }))
    confirm = await screen.findByTestId('manual-delete-confirm')
    await user.click(
      within(confirm).getByRole('button', { name: 'Usuń import' }),
    )

    await waitFor(() => {
      expect(deleteRequests[0]?.pathname).toBe(
        '/api/v1/admin/manual-imports/7',
      )
    })
    await waitFor(() => {
      expect(
        screen.queryByTestId('manual-delete-confirm'),
      ).not.toBeInTheDocument()
    })
  })

  it('maps upload API failures to Polish and keeps the dialog open', async () => {
    const user = userEvent.setup()
    server.use(sourcesHandler(), importsHandler(() => []))
    apiUploadMock.mockRejectedValue(
      new ApiError(409, 'conflict', 'źródło nie przyjmuje ręcznych plików'),
    )

    renderPage()
    const dialog = await openUploadDialog(user)
    await chooseOption(user, dialog, 'Źródło importu', 'RepeaterBook')
    await user.upload(
      within(dialog).getByLabelText('Plik importu'),
      new File(['a,b\n'], 'a.csv', { type: 'text/csv' }),
    )
    await user.click(
      within(dialog).getByRole('checkbox', {
        name: 'Potwierdzam prawo do użycia pliku',
      }),
    )
    await user.click(within(dialog).getByRole('button', { name: 'Wgraj' }))

    const alert = await within(dialog).findByRole('alert')
    expect(alert).toHaveTextContent(
      'Operacja nie może zostać wykonana z powodu konfliktu danych.',
    )
    expect(alert).not.toHaveTextContent('źródło nie przyjmuje ręcznych plików')
    expect(screen.getByTestId('manual-upload-dialog')).toBeInTheDocument()
  })

  it('resets the upload form after cancel and reopen', async () => {
    const user = userEvent.setup()
    server.use(sourcesHandler(), importsHandler(() => []))

    renderPage()
    let dialog = await openUploadDialog(user)
    await chooseOption(user, dialog, 'Źródło importu', 'RepeaterBook')
    await user.upload(
      within(dialog).getByLabelText('Plik importu'),
      new File(['a,b\n'], 'repeaters.csv', { type: 'text/csv' }),
    )
    await user.click(
      within(dialog).getByRole('checkbox', {
        name: 'Potwierdzam prawo do użycia pliku',
      }),
    )

    await user.click(within(dialog).getByRole('button', { name: 'Anuluj' }))
    await waitFor(() => {
      expect(
        screen.queryByTestId('manual-upload-dialog'),
      ).not.toBeInTheDocument()
    })

    dialog = await openUploadDialog(user)
    expect(
      within(dialog).getByRole('combobox', { name: 'Źródło importu' }),
    ).toHaveTextContent('Wybierz źródło…')
    expect(within(dialog).getByLabelText('Plik importu')).toHaveValue('')
    expect(
      within(dialog).getByRole('checkbox', {
        name: 'Potwierdzam prawo do użycia pliku',
      }),
    ).not.toBeChecked()
  })

  it('validates upload fields, links errors, focuses the first invalid field and submits via the form', async () => {
    const user = userEvent.setup()
    server.use(sourcesHandler(), importsHandler(() => []))
    apiUploadMock.mockResolvedValue(makeImport())

    renderPage()
    const dialog = await openUploadDialog(user)

    await user.click(within(dialog).getByRole('button', { name: 'Wgraj' }))

    const source = within(dialog).getByRole('combobox', {
      name: 'Źródło importu',
    })
    const fileInput = within(dialog).getByLabelText('Plik importu')
    const license = within(dialog).getByRole('checkbox', {
      name: 'Potwierdzam prawo do użycia pliku',
    })

    expect(source).toHaveAttribute('aria-invalid', 'true')
    expect(source).toHaveAttribute(
      'aria-describedby',
      'manual-import-source-error',
    )
    expect(fileInput).toHaveAttribute('aria-invalid', 'true')
    expect(fileInput).toHaveAttribute(
      'aria-describedby',
      expect.stringContaining('manual-import-file-error'),
    )
    expect(license).toHaveAttribute('aria-invalid', 'true')
    expect(license).toHaveAttribute(
      'aria-describedby',
      expect.stringContaining('manual-import-license-error'),
    )
    expect(
      within(dialog).getByText('Wybierz źródło importu.'),
    ).toBeInTheDocument()
    expect(
      within(dialog).getByText('Wybierz plik do importu.'),
    ).toBeInTheDocument()
    expect(
      within(dialog).getByText('Potwierdź prawo do użycia pliku.'),
    ).toBeInTheDocument()
    await waitFor(() => expect(source).toHaveFocus())

    await chooseOption(user, dialog, 'Źródło importu', 'RepeaterBook')
    await user.upload(
      fileInput,
      new File(['a,b\n'], 'repeaters.csv', { type: 'text/csv' }),
    )
    await user.click(within(dialog).getByRole('button', { name: 'Wgraj' }))

    expect(
      within(dialog).queryByText('Wybierz źródło importu.'),
    ).not.toBeInTheDocument()
    expect(
      within(dialog).queryByText('Wybierz plik do importu.'),
    ).not.toBeInTheDocument()
    await waitFor(() => expect(license).toHaveFocus())

    await user.click(license)
    fireEvent.submit(
      within(dialog).getByRole('button', { name: 'Wgraj' }).closest('form')!,
    )

    await waitFor(() => expect(apiUploadMock).toHaveBeenCalledTimes(1))
  })

  it('rejects an oversized file with a linked field error and focuses the file input', async () => {
    const user = userEvent.setup()
    server.use(
      sourcesHandler([
        makeSource({ manual_max_bytes: 10, manual_file_types: ['csv'] }),
      ]),
      importsHandler(() => []),
    )

    renderPage()
    const dialog = await openUploadDialog(user)
    await chooseOption(user, dialog, 'Źródło importu', 'RepeaterBook')
    const fileInput = within(dialog).getByLabelText('Plik importu')
    await user.upload(
      fileInput,
      new File(['callsign,frequency\nSQ1ABC,145.500\n'], 'repeaters.csv', {
        type: 'text/csv',
      }),
    )
    await user.click(
      within(dialog).getByRole('checkbox', {
        name: 'Potwierdzam prawo do użycia pliku',
      }),
    )
    await user.click(within(dialog).getByRole('button', { name: 'Wgraj' }))

    expect(
      await within(dialog).findByText(/Plik jest za duży/),
    ).toBeInTheDocument()
    expect(fileInput).toHaveAttribute('aria-invalid', 'true')
    await waitFor(() => expect(fileInput).toHaveFocus())
    expect(apiUploadMock).not.toHaveBeenCalled()
  })

  it('rejects an extensionless filename with a linked field error', async () => {
    const user = userEvent.setup()
    server.use(sourcesHandler(), importsHandler(() => []))
    apiUploadMock.mockResolvedValue(makeImport())

    renderPage()
    const dialog = await openUploadDialog(user)
    await chooseOption(user, dialog, 'Źródło importu', 'RepeaterBook')
    const fileInput = within(dialog).getByLabelText('Plik importu')
    await user.upload(
      fileInput,
      new File(['callsign,frequency\nSQ1ABC,145.500\n'], 'repeaters', {
        type: 'text/plain',
      }),
    )
    await user.click(
      within(dialog).getByRole('checkbox', {
        name: 'Potwierdzam prawo do użycia pliku',
      }),
    )
    await user.click(within(dialog).getByRole('button', { name: 'Wgraj' }))

    expect(
      await within(dialog).findByText(
        'Niedozwolony typ pliku. Dozwolone rozszerzenia: csv, json, zip.',
      ),
    ).toBeInTheDocument()
    expect(fileInput).toHaveAttribute('aria-invalid', 'true')
    expect(fileInput).toHaveAttribute(
      'aria-describedby',
      expect.stringContaining('manual-import-file-error'),
    )
    await waitFor(() => expect(fileInput).toHaveFocus())
    expect(apiUploadMock).not.toHaveBeenCalled()
  })

  it('shows an exclusive error with retry and hides empty state or pagination', async () => {
    let calls = 0
    const user = userEvent.setup()

    server.use(
      sourcesHandler(),
      http.get('/api/v1/admin/manual-imports', () => {
        calls += 1
        if (calls === 1) {
          return HttpResponse.json(
            { error: { code: 'internal', message: 'manual list exploded' } },
            { status: 500 },
          )
        }
        return HttpResponse.json({
          imports: [makeImport()],
          total: 1,
        })
      }),
    )

    renderPage()

    const alert = await screen.findByRole('alert')
    expect(alert).toHaveTextContent(
      'Wystąpił błąd serwera. Spróbuj ponownie później.',
    )
    expect(alert).not.toHaveTextContent('manual list exploded')
    expect(screen.queryByTestId('manual-imports-table')).not.toBeInTheDocument()
    expect(screen.queryByText(/Brak plików w kolejce/)).not.toBeInTheDocument()
    expect(
      screen.queryByRole('navigation', { name: 'Paginacja' }),
    ).not.toBeInTheDocument()

    await user.click(
      within(alert).getByRole('button', { name: 'Spróbuj ponownie' }),
    )

    expect(await screen.findByTestId('manual-imports-table')).toBeInTheDocument()
    expect(calls).toBe(2)
  })

  it('restores filters, search and page from the URL, resets page on filter change and follows back navigation', async () => {
    const user = userEvent.setup()
    const imports = Array.from({ length: 20 }, (_, index) =>
      makeImport({ id: index + 1, filename: `file-${index}.csv` }),
    )
    server.use(sourcesHandler(), importsHandler(() => imports, 45))

    const { router } = renderApp({
      route: '/admin/manual-imports?source=KRRIT&status=FAILED&q=lic&page=2',
    })

    expect(
      await screen.findByRole('searchbox', { name: 'Szukaj pliku importu' }),
    ).toHaveValue('lic')
    await waitFor(() => {
      const last = listRequests.at(-1)
      expect(last?.searchParams.get('source')).toBe('KRRIT')
      expect(last?.searchParams.get('status')).toBe('FAILED')
      expect(last?.searchParams.get('q')).toBe('lic')
      expect(last?.searchParams.get('limit')).toBe('20')
      expect(last?.searchParams.get('offset')).toBe('20')
    })
    expect(await screen.findByText('Strona 2 z 3')).toBeInTheDocument()
    expect(await screen.findByText('file-0.csv')).toBeInTheDocument()

    await chooseOption(user, document.body, 'Filtr statusu', 'Wszystkie statusy')

    await waitFor(() => {
      expect(router.state.location.search).toBe('?q=lic&source=KRRIT')
    })
    await waitFor(() => {
      const last = listRequests.at(-1)
      expect(last?.searchParams.get('status')).toBeNull()
      expect(last?.searchParams.get('offset')).toBe('0')
      expect(last?.searchParams.get('source')).toBe('KRRIT')
    })

    await act(async () => {
      await router.navigate(-1)
    })

    await waitFor(() => {
      expect(router.state.location.search).toBe(
        '?q=lic&source=KRRIT&status=FAILED&page=2',
      )
    })
    await waitFor(() => {
      const last = listRequests.at(-1)
      expect(last?.searchParams.get('status')).toBe('FAILED')
      expect(last?.searchParams.get('offset')).toBe('20')
    })
  })

  it('drops invalid params, omits defaults with replace, debounces search and clears filters', async () => {
    server.use(sourcesHandler(), importsHandler(() => [makeImport()]))
    const user = userEvent.setup()
    const { router } = renderApp({
      route: '/admin/manual-imports?status=NOPE&page=0&q=%20&extra=1',
    })

    await waitFor(() => {
      expect(router.state.location.search).toBe('')
    })
    await waitFor(() => {
      const last = listRequests.at(-1)
      expect(last?.searchParams.get('status')).toBeNull()
      expect(last?.searchParams.get('q')).toBeNull()
      expect(last?.searchParams.get('offset')).toBe('0')
    })

    await chooseOption(user, document.body, 'Filtr źródła', 'RepeaterBook')
    await waitFor(() =>
      expect(router.state.location.search).toBe('?source=REPEATERBOOK'),
    )

    const requestCount = listRequests.length
    const searchbox = screen.getByRole('searchbox', {
      name: 'Szukaj pliku importu',
    })
    fireEvent.change(searchbox, { target: { value: 'repeaters ' } })

    expect(searchbox).toHaveValue('repeaters ')
    expect(router.state.location.search).toBe('?source=REPEATERBOOK')
    expect(listRequests.length).toBe(requestCount)

    await waitFor(() => {
      expect(router.state.location.search).toBe(
        '?q=repeaters&source=REPEATERBOOK',
      )
    })
    await waitFor(() => {
      const last = listRequests.at(-1)
      expect(last?.searchParams.get('q')).toBe('repeaters')
      expect(last?.searchParams.get('source')).toBe('REPEATERBOOK')
      expect(last?.searchParams.get('offset')).toBe('0')
    })
    expect(searchbox).toHaveValue('repeaters ')

    await user.click(screen.getByRole('button', { name: 'Wyczyść filtry' }))

    await waitFor(() => {
      expect(router.state.location.search).toBe('')
    })
    expect(
      screen.getByRole('searchbox', { name: 'Szukaj pliku importu' }),
    ).toHaveValue('')
    await waitFor(() => {
      const last = listRequests.at(-1)
      expect(last?.searchParams.get('q')).toBeNull()
      expect(last?.searchParams.get('source')).toBeNull()
      expect(last?.searchParams.get('offset')).toBe('0')
    })
  })

  it('renders imports as mobile cards with Polish labels and touch actions', async () => {
    installMobileMatchMedia()
    server.use(
      sourcesHandler(),
      importsHandler(() => [
        makeImport({ status: 'FAILED', error: 'brak kolumn' }),
      ]),
    )

    renderPage()

    const wrapper = await screen.findByTestId('manual-imports-table')
    expect(
      wrapper.querySelector('[data-slot="data-table"]'),
    ).toHaveAttribute('data-mode', 'cards')
    expect(screen.queryByRole('table')).not.toBeInTheDocument()

    const card = await screen.findByTestId('manual-import-row')
    expect(within(card).getByText('repeaters.csv')).toBeInTheDocument()
    expect(within(card).getByText('Nieudany')).toBeInTheDocument()
    expect(within(card).getByText('RepeaterBook')).toBeInTheDocument()
    expect(within(card).getByText('REPEATERBOOK')).toBeInTheDocument()
    expect(within(card).getByText('2 KB')).toBeInTheDocument()
    expect(within(card).getByText('brak kolumn')).toBeInTheDocument()
    expect(within(card).queryByText('FAILED')).not.toBeInTheDocument()

    const deleteButton = within(card).getByRole('button', {
      name: 'Usuń import 1',
    })
    expect(deleteButton).toHaveClass(
      'pointer-coarse:min-h-11',
      'pointer-coarse:min-w-11',
    )
  })

  it('replaces an out-of-range page with the last valid page, preserving filters, search and pagination', async () => {
    const imports = Array.from({ length: 45 }, (_, index) =>
      makeImport({ id: index + 1, filename: `file-${index}.csv` }),
    )
    server.use(
      sourcesHandler(),
      http.get('/api/v1/admin/manual-imports', ({ request }) => {
        const url = new URL(request.url)
        listRequests.push(url)
        const offset = Number(url.searchParams.get('offset') ?? 0)
        const limit = Number(url.searchParams.get('limit') ?? 20)
        return HttpResponse.json({
          imports: imports.slice(offset, offset + limit),
          total: imports.length,
        })
      }),
    )

    const { router } = renderApp({
      route:
        '/admin/manual-imports?source=KRRIT&status=FAILED&q=lic&page=99',
    })

    expect(await screen.findByText('file-40.csv')).toBeInTheDocument()
    expect(router.state.location.search).toBe(
      '?q=lic&source=KRRIT&status=FAILED&page=3',
    )
    expect(await screen.findByText('Strona 3 z 3')).toBeInTheDocument()
    expect(
      screen.queryByText(/Brak plików w kolejce/),
    ).not.toBeInTheDocument()
    await waitFor(() => {
      expect(
        listRequests.map((url) => url.searchParams.get('offset')),
      ).toEqual([
        String((99 - 1) * 20),
        String((3 - 1) * 20),
      ])
    })
    await new Promise((resolve) => setTimeout(resolve, 30))
    expect(listRequests).toHaveLength(2)

    await act(async () => {
      await router.navigate(-1)
    })
    await waitFor(() => {
      expect(router.state.location.search).toBe(
        '?q=lic&source=KRRIT&status=FAILED&page=3',
      )
    })
  })

  it('keeps the URL and empty state when an out-of-range page has total=0', async () => {
    server.use(sourcesHandler(), importsHandler(() => [], 0))
    const { router } = renderApp({
      route: '/admin/manual-imports?source=KRRIT&status=FAILED&q=lic&page=4',
    })

    expect(
      await screen.findByText(/Brak plików w kolejce/),
    ).toBeInTheDocument()
    expect(router.state.location.search).toBe(
      '?q=lic&source=KRRIT&status=FAILED&page=4',
    )
    expect(
      screen.queryByRole('navigation', { name: 'Paginacja' }),
    ).not.toBeInTheDocument()
    await new Promise((resolve) => setTimeout(resolve, 30))
    expect(listRequests).toHaveLength(1)
    expect(router.state.location.search).toBe(
      '?q=lic&source=KRRIT&status=FAILED&page=4',
    )
  })

  it('keeps the last known imports and hides pagination when a background refresh fails', async () => {
    vi.useFakeTimers({ toFake: ['setInterval', 'clearInterval'] })
    let calls = 0
    const imports = Array.from({ length: 20 }, (_, index) =>
      makeImport({ id: index + 1, filename: `file-${index}.csv` }),
    )

    server.use(
      sourcesHandler(),
      http.get('/api/v1/admin/manual-imports', () => {
        calls += 1
        if (calls === 1) {
          return HttpResponse.json({ imports, total: 45 })
        }
        return HttpResponse.json(
          { error: { code: 'internal', message: 'manual down' } },
          { status: 500 },
        )
      }),
    )

    renderPage()
    expect(await screen.findByTestId('manual-imports-table')).toBeInTheDocument()
    expect(await screen.findByText('Strona 1 z 3')).toBeInTheDocument()

    await act(async () => {
      await vi.advanceTimersByTimeAsync(15_000)
    })

    expect(
      await screen.findByText(
        'Nie udało się odświeżyć importów ręcznych. Pokazuję ostatnie znane dane.',
      ),
    ).toBeInTheDocument()
    expect(screen.getByTestId('manual-imports-table')).toBeInTheDocument()
    expect(
      screen.queryByRole('navigation', { name: 'Paginacja' }),
    ).not.toBeInTheDocument()
  })
})
