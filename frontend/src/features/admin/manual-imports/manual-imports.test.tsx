import { screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { http, HttpResponse } from 'msw'
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest'

import { ApiError } from '@/lib/api'
import { AdminManualImportsPage } from '@/routes/AdminManualImportsPage'
import { server } from '@/test/msw'
import { renderWithProviders } from '@/test/render'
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
  vi.restoreAllMocks()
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

function makeImport(overrides: Partial<ManualImportSummary> = {}): ManualImportSummary {
  return {
    id: 1,
    source_key: 'REPEATERBOOK',
    filename: 'repeaters.csv',
    content_sha256: 'abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789',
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

function sourcesHandler() {
  return http.get('/api/v1/admin/sources', () =>
    HttpResponse.json({
      sources: [
        makeSource(),
        makeSource({
          key: 'KRRIT',
          name: 'KRRiT broadcast licences',
          acquisition_mode: 'MANUAL_ONLY',
          manual_file_types: ['pdf', 'zip'],
        }),
      ],
    }),
  )
}

function importsHandler(getImports: () => ManualImportSummary[]) {
  return http.get('/api/v1/admin/manual-imports', ({ request }) => {
    listRequests.push(new URL(request.url))
    const imports = getImports()
    return HttpResponse.json({ imports, total: imports.length })
  })
}

function renderPage() {
  return renderWithProviders(<AdminManualImportsPage />, {
    route: '/admin/manual-imports',
  })
}

async function openUploadDialog(user: ReturnType<typeof userEvent.setup>) {
  await user.click(await screen.findByRole('button', { name: 'Wgraj plik' }))
  return screen.findByTestId('manual-upload-dialog')
}

describe('AdminManualImportsPage', () => {
  it('lists imports with status and checksum', async () => {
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

    expect(await screen.findByTestId('admin-manual-imports-page')).toBeInTheDocument()
    const table = await screen.findByTestId('manual-imports-table')
    expect(within(table).getByText('repeaters.csv')).toBeInTheDocument()
    expect(within(table).getByText('UPLOADED')).toBeInTheDocument()
    expect(within(table).getByText('abcdef012345')).toBeInTheDocument()
    expect(within(table).getByText('licences.pdf')).toBeInTheDocument()
    expect(within(table).getByText('FAILED')).toBeInTheDocument()
  })

  it('filters by source and status', async () => {
    const user = userEvent.setup()
    server.use(sourcesHandler(), importsHandler(() => [makeImport()]))

    renderPage()
    await screen.findByText('repeaters.csv')

    await user.click(screen.getByRole('combobox', { name: 'Filtr źródła' }))
    await user.click(await screen.findByRole('option', { name: 'KRRIT' }))

    await waitFor(() => {
      expect(listRequests.at(-1)?.searchParams.get('source')).toBe('KRRIT')
    })

    await user.click(screen.getByRole('combobox', { name: 'Filtr statusu' }))
    await user.click(await screen.findByRole('option', { name: 'FAILED' }))

    await waitFor(() => {
      expect(listRequests.at(-1)?.searchParams.get('status')).toBe('FAILED')
    })
  })

  it('uploads a file with license confirmation', async () => {
    const user = userEvent.setup()
    server.use(sourcesHandler(), importsHandler(() => []))
    apiUploadMock.mockResolvedValue(makeImport())

    renderPage()
    const dialog = await openUploadDialog(user)

    await user.selectOptions(
      within(dialog).getByRole('combobox', { name: 'Źródło importu' }),
      'REPEATERBOOK',
    )

    const file = new File(['callsign,frequency\nSQ1ABC,145.500\n'], 'repeaters.csv', {
      type: 'text/csv',
    })
    await user.upload(within(dialog).getByLabelText('Plik importu'), file)
    await user.click(
      within(dialog).getByLabelText('Potwierdzam prawo do użycia pliku'),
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

  it('offers retry and delete only for failed imports', async () => {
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
    const confirm = await screen.findByTestId('manual-delete-confirm')
    await user.click(within(confirm).getByRole('button', { name: 'Usuń import' }))

    await waitFor(() => {
      expect(deleteRequests[0]?.pathname).toBe('/api/v1/admin/manual-imports/7')
    })
  })

  it('shows an API error when upload is rejected', async () => {
    const user = userEvent.setup()
    server.use(
      sourcesHandler(),
      importsHandler(() => []),
    )
    apiUploadMock.mockRejectedValue(
      new ApiError(409, 'conflict', 'źródło nie przyjmuje ręcznych plików'),
    )

    renderPage()
    const dialog = await openUploadDialog(user)
    await user.selectOptions(
      within(dialog).getByRole('combobox', { name: 'Źródło importu' }),
      'REPEATERBOOK',
    )
    await user.upload(
      within(dialog).getByLabelText('Plik importu'),
      new File(['a,b\n'], 'a.csv', { type: 'text/csv' }),
    )
    await user.click(
      within(dialog).getByLabelText('Potwierdzam prawo do użycia pliku'),
    )
    const submit = within(dialog).getByRole('button', { name: 'Wgraj' })
    expect(submit).toBeEnabled()
    await user.click(submit)

    expect(
      await screen.findByText('źródło nie przyjmuje ręcznych plików'),
    ).toBeInTheDocument()
  })

  it('resets the upload form after cancel and reopen', async () => {
    const user = userEvent.setup()
    server.use(sourcesHandler(), importsHandler(() => []))

    renderPage()
    let dialog = await openUploadDialog(user)
    await user.selectOptions(
      within(dialog).getByRole('combobox', { name: 'Źródło importu' }),
      'REPEATERBOOK',
    )
    await user.upload(
      within(dialog).getByLabelText('Plik importu'),
      new File(['a,b\n'], 'repeaters.csv', { type: 'text/csv' }),
    )
    await user.click(
      within(dialog).getByLabelText('Potwierdzam prawo do użycia pliku'),
    )
    expect(within(dialog).getByRole('button', { name: 'Wgraj' })).toBeEnabled()

    await user.click(within(dialog).getByRole('button', { name: 'Anuluj' }))
    await waitFor(() => {
      expect(screen.queryByTestId('manual-upload-dialog')).not.toBeInTheDocument()
    })

    dialog = await openUploadDialog(user)
    expect(within(dialog).getByRole('button', { name: 'Wgraj' })).toBeDisabled()
    expect(
      within(dialog).getByRole('combobox', { name: 'Źródło importu' }),
    ).toHaveValue('')
  })
})
