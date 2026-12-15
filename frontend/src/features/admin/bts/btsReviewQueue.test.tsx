import { act, fireEvent, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { http, HttpResponse } from 'msw'
import { toast } from 'sonner'
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest'

import {
  BTS_OPENCELLID_ATTRIBUTION,
  BTS_UKE_ATTRIBUTION,
  BTS_UKE_LICENSE,
} from '@/features/bts/bts'
import {
  BTS_ACTIVE_OVERRIDES_QUERY_KEY,
  BtsReviewQueuePage as AdminBtsReviewQueuePage,
} from '@/features/admin/bts/BtsReviewQueuePage'
import { expectHeadingHierarchy } from '@/test/accessibility'
import { server } from '@/test/msw'
import { renderWithProviders } from '@/test/render'
import type {
  BtsAmbiguousCandidate,
  BtsAmbiguousCell,
  BtsMatchOverride,
  BtsOverviewResponse,
} from '@/types/api'

vi.mock('sonner', () => ({
  toast: {
    success: vi.fn(),
    error: vi.fn(),
  },
}))

const AMBIGUOUS_URI = '/api/v1/admin/bts/ambiguous'
const OVERRIDES_URI = '/api/v1/admin/bts/overrides'
const OVERVIEW_URI = '/api/v1/admin/bts/overview'

beforeAll(() => {
  // Radix Dialog uses pointer-capture and scroll APIs that jsdom lacks.
  Element.prototype.hasPointerCapture = () => false
  Element.prototype.setPointerCapture = () => {}
  Element.prototype.releasePointerCapture = () => {}
  Element.prototype.scrollIntoView = () => {}
})

beforeEach(() => {
  vi.clearAllMocks()
  server.use(
    http.get(OVERRIDES_URI, () => HttpResponse.json({ overrides: [] })),
    http.get(OVERVIEW_URI, () => HttpResponse.json(makeOverview())),
  )
})

afterEach(() => {
  vi.restoreAllMocks()
})

function makeOverview(
  overrides: Partial<BtsOverviewResponse> = {},
): BtsOverviewResponse {
  return {
    source: { key: 'BTS_MATCH', enabled: true, license_status: 'approved' },
    opencellid_source: {
      key: 'OPENCELLID',
      enabled: true,
      license_status: 'approved',
    },
    worker: {
      worker: 'bts-matcher',
      status: 'OK',
      enabled: true,
      has_run: true,
      last_started_at: '2026-12-09T10:00:00Z',
      last_finished_at: '2026-12-09T10:05:00Z',
      last_success_at: '2026-12-09T10:05:00Z',
      last_error: null,
    },
    counts: {
      bts_canonical_sites: 0,
      bts_matched_sites: 0,
      bts_ambiguous_sites: 0,
      opencellid_cells: 0,
    },
    active_overrides: 0,
    active_operator_aliases: 0,
    last_matcher_success_at: '2026-12-09T10:05:00Z',
    last_matcher_failure_at: null,
    ...overrides,
  }
}

function makeCandidate(
  overrides: Partial<BtsAmbiguousCandidate> = {},
): BtsAmbiguousCandidate {
  return {
    site_key: 'uke:aaaaaaaaaaaaaaaa',
    operator_key: 'play',
    distance_m: 25,
    network_types: ['LTE'],
    permit_number: 'PERMIT-A',
    site_ref: 'SITE-A',
    ...overrides,
  }
}

function makeCell(
  overrides: Partial<BtsAmbiguousCell> = {},
): BtsAmbiguousCell {
  return {
    cell_site_id: 42,
    mcc: 260,
    mnc: 6,
    lac: 100,
    cid: 200,
    radio: 'LTE',
    range_m: 500,
    samples: 30,
    location: { lat: 52.2, lon: 21.0 },
    active_override: null,
    candidates: [
      makeCandidate(),
      makeCandidate({
        site_key: 'uke:bbbbbbbbbbbbbbbb',
        distance_m: 120,
        permit_number: 'PERMIT-B',
        site_ref: 'SITE-B',
      }),
    ],
    ...overrides,
  }
}

function makeOverride(
  overrides: Partial<BtsMatchOverride> = {},
): BtsMatchOverride {
  return {
    id: 7,
    cell_site_id: 42,
    action: 'MATCH',
    target_site_key: 'uke:aaaaaaaaaaaaaaaa',
    reason: 'korekta po przeglądzie',
    created_by: 'admin-1',
    created_at: '2026-12-01T10:00:00Z',
    revoked_at: null,
    revoked_by: null,
    ...overrides,
  }
}

function renderPage() {
  return renderWithProviders(<AdminBtsReviewQueuePage />, {
    route: '/admin/bts/review-queue',
  })
}

describe('AdminBtsReviewQueuePage', () => {
  it('lists ambiguous cells with their candidate UKE sites in Polish', async () => {
    server.use(
      http.get(AMBIGUOUS_URI, () =>
        HttpResponse.json({
          cells: [
            makeCell(),
            makeCell({
              cell_site_id: 43,
              candidates: [],
              location: null,
            }),
          ],
        }),
      ),
    )

    renderPage()

    const heading = await screen.findByRole('heading', {
      name: 'Kolejka BTS (niejednoznaczne komórki)',
    })
    expect(heading).toHaveProperty('tagName', 'H1')
    expect(
      screen.getByText(/następnym uruchomieniu dopasowywania BTS/i),
    ).toBeInTheDocument()
    expect(screen.queryByText(/matcher/i)).not.toBeInTheDocument()
    expect(screen.queryByText('AMBIGUOUS')).not.toBeInTheDocument()

    const rows = await screen.findAllByTestId('ambiguous-cell-row')
    expect(rows).toHaveLength(2)

    expect(
      screen.getByRole('heading', { level: 2, name: 'Do weryfikacji' }),
    ).toBeInTheDocument()
    expect(
      await screen.findByRole('heading', {
        level: 2,
        name: 'Aktywne nadpisania',
      }),
    ).toBeInTheDocument()
    expect(
      within(rows[0]!).getByRole('heading', {
        level: 3,
        name: 'Komórka 42',
      }),
    ).toBeInTheDocument()
    expectHeadingHierarchy()

    const first = rows[0]
    expect(within(first).getByText('Wymaga weryfikacji')).toBeInTheDocument()
    expect(
      within(first).getByText(/MCC 260 · MNC 6 · LAC 100 · CID 200/).tagName,
    ).toBe('CODE')
    expect(within(first).getAllByText('LTE').length).toBeGreaterThan(0)
    expect(within(first).getByText(/próbki: 30/)).toBeInTheDocument()
    expect(within(first).getByText(/zasięg: 500 m/)).toBeInTheDocument()

    const candidates = within(first).getAllByTestId('ambiguous-candidate')
    expect(candidates).toHaveLength(2)
    expect(within(candidates[0]).getByText('Play')).toBeInTheDocument()
    expect(within(candidates[0]).getByText('Identyfikator BTS:')).toBeInTheDocument()
    expect(
      within(candidates[0]).getByText('uke:aaaaaaaaaaaaaaaa').tagName,
    ).toBe('CODE')
    expect(within(candidates[0]).getByText('Pozwolenie UKE:')).toBeInTheDocument()
    expect(within(candidates[0]).getByText('PERMIT-A').tagName).toBe('CODE')
    expect(within(candidates[0]).getByText('Oznaczenie UKE:')).toBeInTheDocument()
    expect(within(candidates[0]).getByText('SITE-A').tagName).toBe('CODE')
    expect(within(candidates[0]).getByText('25 m')).toBeInTheDocument()
    expect(
      within(candidates[0]).queryByText('PERMIT-A · SITE-A'),
    ).not.toBeInTheDocument()

    expect(
      within(rows[1]).getByText(/Brak kompatybilnych kandydatów UKE/i),
    ).toBeInTheDocument()
  })

  it('translates radio and network type enum codes and keeps unknown ones secondary', async () => {
    server.use(
      http.get(AMBIGUOUS_URI, () =>
        HttpResponse.json({
          cells: [
            makeCell({
              radio: 'NR',
              candidates: [
                makeCandidate({
                  network_types: ['NR', 'UNKNOWN', 'CUSTOM_TECH'],
                }),
              ],
            }),
          ],
        }),
      ),
    )

    renderPage()

    const row = await screen.findByTestId('ambiguous-cell-row')
    expect(within(row).getAllByText('5G NR').length).toBeGreaterThanOrEqual(2)
    expect(within(row).getByText('Nieznana')).toBeInTheDocument()
    const unknownCode = within(row).getByText('CUSTOM_TECH')
    expect(unknownCode.tagName).toBe('CODE')
    expect(within(row).queryByText('NR')).not.toBeInTheDocument()
    expect(within(row).queryByText('UNKNOWN')).not.toBeInTheDocument()
  })

  it('shows the exact UKE CC BY 4.0 and OpenCelliD CC BY-SA attribution', async () => {
    server.use(
      http.get(AMBIGUOUS_URI, () => HttpResponse.json({ cells: [] })),
    )

    renderPage()

    const uke = await screen.findByTestId('bts-review-queue-uke-attribution')
    expect(uke).toHaveTextContent(BTS_UKE_LICENSE)
    expect(uke).toHaveTextContent(BTS_UKE_ATTRIBUTION)
    expect(uke).toHaveTextContent(
      `UKE — CC BY 4.0 (Urząd Komunikacji Elektronicznej)`,
    )

    const attribution = screen.getByTestId(
      'bts-review-queue-opencellid-attribution',
    )
    expect(attribution).toHaveTextContent(BTS_OPENCELLID_ATTRIBUTION)
    expect(attribution).toHaveTextContent('CC BY-SA 4.0')
  })

  it('creates a MATCH override with a required reason and confirms', async () => {
    let posted: unknown = null
    const cells: BtsAmbiguousCell[] = [makeCell()]

    server.use(
      http.get(AMBIGUOUS_URI, () => HttpResponse.json({ cells })),
      http.post(OVERRIDES_URI, async ({ request }) => {
        posted = await request.json()
        return HttpResponse.json(makeOverride({ id: 7 }), { status: 201 })
      }),
    )

    const user = userEvent.setup()
    renderPage()

    const row = await screen.findByTestId('ambiguous-cell-row')
    await user.click(
      within(row).getAllByRole('button', { name: /Połącz z tym BTS:/ })[0],
    )

    const dialog = await screen.findByRole('dialog', {
      name: 'Potwierdź decyzję',
    })
    const summary = within(dialog).getByTestId('decision-summary')
    expect(summary).toHaveTextContent(/Play/)
    expect(summary).toHaveTextContent(/25 m/)
    expect(within(summary).getByText('uke:aaaaaaaaaaaaaaaa').tagName).toBe(
      'CODE',
    )

    await user.click(within(dialog).getByRole('button', { name: 'Połącz z tym BTS' }))
    const reasonInput = screen.getByLabelText('Uzasadnienie (wymagane)')
    expect(
      await screen.findByText('Podaj krótkie uzasadnienie.'),
    ).toBeInTheDocument()
    expect(reasonInput).toHaveAttribute('aria-invalid', 'true')
    expect(reasonInput.getAttribute('aria-describedby')).toContain(
      'override-reason-error',
    )
    expect(reasonInput).toHaveFocus()
    expect(posted).toBeNull()

    await user.type(reasonInput, 'korekta po przeglądzie')
    await user.click(within(dialog).getByRole('button', { name: 'Połącz z tym BTS' }))

    await waitFor(() => {
      expect(posted).toEqual({
        cell_site_id: 42,
        action: 'MATCH',
        target_site_key: 'uke:aaaaaaaaaaaaaaaa',
        reason: 'korekta po przeglądzie',
      })
    })
    await waitFor(() => {
      expect(screen.queryByRole('dialog')).not.toBeInTheDocument()
    })
    expect(toast.success).toHaveBeenCalled()
  })

  it('validates the reason length, keeps a bounded scrollable dialog, and submits on Enter', async () => {
    let posted: unknown = null
    server.use(
      http.get(AMBIGUOUS_URI, () =>
        HttpResponse.json({ cells: [makeCell()] }),
      ),
      http.post(OVERRIDES_URI, async ({ request }) => {
        posted = await request.json()
        return HttpResponse.json(makeOverride(), { status: 201 })
      }),
    )

    const user = userEvent.setup()
    renderPage()

    const row = await screen.findByTestId('ambiguous-cell-row')
    await user.click(
      within(row).getAllByRole('button', { name: /Połącz z tym BTS:/ })[0],
    )
    const dialog = await screen.findByRole('dialog', {
      name: 'Potwierdź decyzję',
    })
    expect(dialog).toHaveClass('max-h-[calc(100dvh-2rem)]')
    expect(dialog.querySelector('[data-slot="dialog-body"]')).toHaveClass(
      'overflow-y-auto',
    )

    const reasonInput = within(dialog).getByLabelText(
      'Uzasadnienie (wymagane)',
    )
    fireEvent.change(reasonInput, { target: { value: 'x'.repeat(501) } })
    await user.click(within(dialog).getByRole('button', { name: 'Połącz z tym BTS' }))
    expect(
      await screen.findByText(
        'Uzasadnienie może mieć najwyżej 500 znaków.',
      ),
    ).toBeInTheDocument()
    expect(reasonInput).toHaveFocus()
    expect(posted).toBeNull()

    await user.clear(reasonInput)
    await user.type(reasonInput, 'korekta z klawiatury{enter}')

    await waitFor(() => {
      expect(posted).toEqual({
        cell_site_id: 42,
        action: 'MATCH',
        target_site_key: 'uke:aaaaaaaaaaaaaaaa',
        reason: 'korekta z klawiatury',
      })
    })
    await waitFor(() => {
      expect(screen.queryByRole('dialog')).not.toBeInTheDocument()
    })
  })

  it('maps override API errors without leaking raw backend text', async () => {
    server.use(
      http.get(AMBIGUOUS_URI, () =>
        HttpResponse.json({ cells: [makeCell()] }),
      ),
      http.post(OVERRIDES_URI, () =>
        HttpResponse.json(
          { error: { code: 'internal', message: 'raw override failure' } },
          { status: 500 },
        ),
      ),
    )

    const user = userEvent.setup()
    renderPage()

    const row = await screen.findByTestId('ambiguous-cell-row')
    await user.click(
      within(row).getAllByRole('button', { name: /Połącz z tym BTS:/ })[0],
    )
    const dialog = await screen.findByRole('dialog', {
      name: 'Potwierdź decyzję',
    })
    await user.type(
      within(dialog).getByLabelText('Uzasadnienie (wymagane)'),
      'korekta',
    )
    await user.click(within(dialog).getByRole('button', { name: 'Połącz z tym BTS' }))

    const alert = await within(dialog).findByRole('alert')
    expect(alert).toHaveTextContent(
      'Wystąpił błąd serwera. Spróbuj ponownie później.',
    )
    expect(alert).not.toHaveTextContent('raw override failure')
    expect(dialog).toBeInTheDocument()

    await user.clear(within(dialog).getByLabelText('Uzasadnienie (wymagane)'))
    fireEvent.submit(within(dialog).getByRole('button', { name: 'Połącz z tym BTS' }).closest('form')!)
    expect(
      await within(dialog).findByText('Podaj krótkie uzasadnienie.'),
    ).toBeInTheDocument()
    expect(
      within(dialog).queryByText(
        'Wystąpił błąd serwera. Spróbuj ponownie później.',
      ),
    ).not.toBeInTheDocument()
  })

  it('creates a LEAVE_CELL_ONLY override for a cell', async () => {
    let posted: unknown = null

    server.use(
      http.get(AMBIGUOUS_URI, () =>
        HttpResponse.json({ cells: [makeCell()] }),
      ),
      http.post(OVERRIDES_URI, async ({ request }) => {
        posted = await request.json()
        return HttpResponse.json(
          makeOverride({ id: 8, action: 'LEAVE_CELL_ONLY', target_site_key: null }),
          { status: 201 },
        )
      }),
    )

    const user = userEvent.setup()
    renderPage()

    const row = await screen.findByTestId('ambiguous-cell-row')
    await user.click(
      within(row).getByRole('button', {
        name: 'Zostaw jako OpenCelliD (komórka 42)',
      }),
    )

    const dialog = await screen.findByRole('dialog', {
      name: 'Potwierdź decyzję',
    })
    await user.type(
      within(dialog).getByLabelText('Uzasadnienie (wymagane)'),
      'bez pewnego kandydata',
    )
    await user.click(
      within(dialog).getByRole('button', { name: 'Zostaw jako OpenCelliD' }),
    )

    await waitFor(() => {
      expect(posted).toEqual({
        cell_site_id: 42,
        action: 'LEAVE_CELL_ONLY',
        reason: 'bez pewnego kandydata',
      })
    })
    expect(toast.success).toHaveBeenCalled()
  })

  it('shows the active override and revokes it after confirmation', async () => {
    let cells: BtsAmbiguousCell[] = [
      makeCell({ active_override: makeOverride() }),
    ]
    let deleted = false

    server.use(
      http.get(AMBIGUOUS_URI, () => HttpResponse.json({ cells })),
      http.delete(`${OVERRIDES_URI}/:id`, () => {
        deleted = true
        cells = [makeCell()]
        return new HttpResponse(null, { status: 204 })
      }),
    )

    const user = userEvent.setup()
    renderPage()

    const row = await screen.findByTestId('ambiguous-cell-row')
    const override = within(row).getByTestId('active-override')
    expect(within(override).getByText('Aktywne nadpisanie')).toBeInTheDocument()
    expect(
      within(override).getByText(/korekta po przeglądzie/),
    ).toBeInTheDocument()
    expect(
      within(row).getByText(
        'Najpierw cofnij aktywne nadpisanie, aby podjąć nową decyzję.',
      ),
    ).toBeInTheDocument()
    expect(
      within(row).queryByRole('button', { name: /Połącz z tym BTS:/ }),
    ).not.toBeInTheDocument()
    expect(
      within(row).queryByRole('button', {
        name: 'Zostaw jako OpenCelliD (komórka 42)',
      }),
    ).not.toBeInTheDocument()
    expect(
      within(row).queryByText(/Kandydaci UKE w promieniu/i),
    ).not.toBeInTheDocument()

    await user.click(
      within(override).getByRole('button', { name: 'Cofnij nadpisanie komórki 42' }),
    )
    const dialog = await screen.findByRole('alertdialog', {
      name: 'Cofnij nadpisanie',
    })
    await user.click(
      within(dialog).getByRole('button', { name: 'Cofnij nadpisanie' }),
    )

    await waitFor(() => expect(deleted).toBe(true))
    await waitFor(() => {
      expect(screen.queryByTestId('active-override')).not.toBeInTheDocument()
    })
    expect(
      (await screen.findAllByRole('button', { name: /Połącz z tym BTS:/ }))
        .length,
    ).toBeGreaterThan(0)
    expect(
      screen.getByRole('button', {
        name: 'Zostaw jako OpenCelliD (komórka 42)',
      }),
    ).toBeInTheDocument()
    expect(
      screen.queryByText(
        'Najpierw cofnij aktywne nadpisanie, aby podjąć nową decyzję.',
      ),
    ).not.toBeInTheDocument()
    expect(toast.success).toHaveBeenCalled()
  })

  it('lists applied overrides and revokes them outside the ambiguous queue', async () => {
    let overrides: BtsMatchOverride[] = [makeOverride({ id: 9 })]
    let deleted = false

    server.use(
      http.get(AMBIGUOUS_URI, () => HttpResponse.json({ cells: [] })),
      http.get(OVERRIDES_URI, () => HttpResponse.json({ overrides })),
      http.delete(`${OVERRIDES_URI}/:id`, () => {
        deleted = true
        overrides = []
        return new HttpResponse(null, { status: 204 })
      }),
    )

    const user = userEvent.setup()
    renderPage()

    expect(
      await screen.findByRole('heading', { name: 'Aktywne nadpisania' }),
    ).toBeInTheDocument()
    const row = await screen.findByTestId('active-overrides-row')
    expect(within(row).getByText('Komórka 42')).toBeInTheDocument()
    expect(within(row).getByText('uke:aaaaaaaaaaaaaaaa').tagName).toBe('CODE')
    expect(within(row).getByText(/korekta po przeglądzie/)).toBeInTheDocument()

    await user.click(
      within(row).getByRole('button', { name: 'Cofnij nadpisanie BTS 9' }),
    )
    const dialog = await screen.findByRole('alertdialog', {
      name: 'Cofnij nadpisanie',
    })
    await user.click(
      within(dialog).getByRole('button', { name: 'Cofnij nadpisanie' }),
    )

    await waitFor(() => expect(deleted).toBe(true))
    await waitFor(() => {
      expect(screen.queryByTestId('active-overrides-row')).not.toBeInTheDocument()
    })
    expect(toast.success).toHaveBeenCalled()
  })

  it('keeps active overrides visible with an inline stale error when refresh fails', async () => {
    let failOverrides = false
    server.use(
      http.get(AMBIGUOUS_URI, () => HttpResponse.json({ cells: [] })),
      http.get(OVERRIDES_URI, () => {
        if (failOverrides) {
          return HttpResponse.json(
            { error: { code: 'internal', message: 'overrides down raw' } },
            { status: 500 },
          )
        }
        return HttpResponse.json({ overrides: [makeOverride({ id: 9 })] })
      }),
      http.get(OVERVIEW_URI, () => HttpResponse.json(makeOverview())),
    )

    const { queryClient } = renderPage()
    const row = await screen.findByTestId('active-overrides-row')
    expect(within(row).getByText('Komórka 42')).toBeInTheDocument()

    failOverrides = true
    await act(async () => {
      await queryClient.refetchQueries({
        queryKey: BTS_ACTIVE_OVERRIDES_QUERY_KEY,
      })
    })

    const section = screen.getByTestId('active-overrides-section')
    const staleError = await within(section).findByRole('alert')
    expect(staleError).toHaveTextContent(
      'Nie udało się odświeżyć aktywnych nadpisań BTS. Pokazuję ostatnie znane dane.',
    )
    expect(section).not.toHaveTextContent('overrides down raw')
    expect(within(section).getByTestId('active-overrides-row')).toBeInTheDocument()
    expect(within(section).getByText(/korekta po przeglądzie/)).toBeInTheDocument()

    failOverrides = false
    await userEvent.setup().click(
      within(staleError).getByRole('button', { name: 'Spróbuj ponownie' }),
    )
    await waitFor(() => {
      expect(
        within(section).queryByText(
          'Nie udało się odświeżyć aktywnych nadpisań BTS. Pokazuję ostatnie znane dane.',
        ),
      ).not.toBeInTheDocument()
    })
    expect(within(section).getByTestId('active-overrides-row')).toBeInTheDocument()
  })

  it('wraps long identifiers and reasons and keeps touch targets on action links', async () => {
    const longSiteKey = `uke:${'a'.repeat(120)}`
    const longReason = `Powód-${'b'.repeat(180)}`
    server.use(
      http.get(AMBIGUOUS_URI, () =>
        HttpResponse.json({
          cells: [
            makeCell({
              candidates: [
                makeCandidate({
                  site_key: longSiteKey,
                  permit_number: `PERMIT-${'c'.repeat(80)}`,
                }),
              ],
            }),
            makeCell({
              cell_site_id: 43,
              active_override: makeOverride({
                cell_site_id: 43,
                reason: longReason,
              }),
            }),
          ],
        }),
      ),
    )

    renderPage()

    const rows = await screen.findAllByTestId('ambiguous-cell-row')
    const siteCode = within(rows[0]).getByText(longSiteKey)
    expect(siteCode.tagName).toBe('CODE')
    expect(siteCode).toHaveClass('break-all')
    const reason = within(rows[1]).getByText(new RegExp(`Powód-${'b'.repeat(20)}`))
    expect(reason).toHaveClass('break-words')
    expect(
      within(rows[1])
        .getByRole('button', { name: 'Cofnij nadpisanie komórki 43' })
        .getAttribute('class'),
    ).toContain('pointer-coarse:min-h-11')
    expect(
      within(rows[0]).getByRole('link', { name: 'Zobacz na mapie' }),
    ).toHaveClass('pointer-coarse:min-h-11')
  })

  it('shows the empty state when an enabled queue is genuinely empty', async () => {
    server.use(
      http.get(AMBIGUOUS_URI, () => HttpResponse.json({ cells: [] })),
    )

    renderPage()

    expect(
      await screen.findByText(/Brak niejednoznacznych komórek/i),
    ).toBeInTheDocument()
    expect(
      screen.queryByTestId('bts-review-queue-gated'),
    ).not.toBeInTheDocument()
    expect(
      screen.queryByTestId('bts-review-queue-not-run'),
    ).not.toBeInTheDocument()
  })

  it('shows a gated notice for a disabled source instead of the resolved empty state', async () => {
    server.use(
      http.get(AMBIGUOUS_URI, () => HttpResponse.json({ cells: [] })),
      http.get(OVERVIEW_URI, () =>
        HttpResponse.json(
          makeOverview({
            source: {
              key: 'BTS_MATCH',
              enabled: false,
              license_status: 'approved',
            },
          }),
        ),
      ),
    )

    renderPage()

    const notice = await screen.findByTestId('bts-review-queue-gated')
    expect(notice).toHaveTextContent(/kolejka jest ukryta/i)
    expect(
      within(notice).getByRole('link', { name: 'Przejdź do przeglądu BTS' }),
    ).toHaveAttribute('href', '/admin/bts')
    expect(
      screen.queryByText(/Brak niejednoznacznych komórek/i),
    ).not.toBeInTheDocument()
  })

  it('shows the gated notice when the licence is not approved', async () => {
    server.use(
      http.get(AMBIGUOUS_URI, () => HttpResponse.json({ cells: [] })),
      http.get(OVERVIEW_URI, () =>
        HttpResponse.json(
          makeOverview({
            source: {
              key: 'BTS_MATCH',
              enabled: true,
              license_status: 'pending',
            },
          }),
        ),
      ),
    )

    renderPage()

    expect(
      await screen.findByTestId('bts-review-queue-gated'),
    ).toBeInTheDocument()
    expect(
      screen.queryByText(/Brak niejednoznacznych komórek/i),
    ).not.toBeInTheDocument()
  })

  it('shows the OpenCelliD-gated notice instead of the resolved empty state', async () => {
    server.use(
      http.get(AMBIGUOUS_URI, () => HttpResponse.json({ cells: [] })),
      http.get(OVERVIEW_URI, () =>
        HttpResponse.json(
          makeOverview({
            opencellid_source: {
              key: 'OPENCELLID',
              enabled: false,
              license_status: 'approved',
            },
          }),
        ),
      ),
    )

    renderPage()

    const notice = await screen.findByTestId(
      'bts-review-queue-opencellid-gated',
    )
    expect(notice).toHaveTextContent(/Źródło OpenCelliD jest wyłączone/i)
    expect(
      within(notice).getByRole('link', { name: 'Przejdź do przeglądu BTS' }),
    ).toHaveAttribute('href', '/admin/bts')
    expect(
      screen.queryByText(/Brak niejednoznacznych komórek/i),
    ).not.toBeInTheDocument()
  })

  it('shows the matcher failure warning with the last error in secondary details', async () => {
    server.use(
      http.get(AMBIGUOUS_URI, () => HttpResponse.json({ cells: [] })),
      http.get(OVERVIEW_URI, () =>
        HttpResponse.json(
          makeOverview({
            worker: {
              worker: 'bts-matcher',
              status: 'FAILED',
              enabled: true,
              has_run: true,
              last_started_at: '2026-12-09T10:00:00Z',
              last_finished_at: '2026-12-09T10:05:00Z',
              last_success_at: '2026-12-08T10:05:00Z',
              last_error: 'matcher boom',
            },
          }),
        ),
      ),
    )

    renderPage()

    const notice = await screen.findByTestId(
      'bts-review-queue-matcher-failed',
    )
    expect(notice).toHaveTextContent(/zakończył się niepowodzeniem/i)
    expect(notice).toHaveAttribute('role', 'alert')
    expect(notice.querySelector('[role="status"]')).toBeNull()
    const errorText = within(notice).getByText(/matcher boom/)
    expect(errorText).toHaveClass('break-words')
    expect(errorText.closest('details')).not.toBeNull()
    expect(
      within(notice).getByRole('link', { name: 'Przejdź do przeglądu BTS' }),
    ).toHaveAttribute('href', '/admin/bts')
    expect(
      screen.queryByText(/Brak niejednoznacznych komórek/i),
    ).not.toBeInTheDocument()
  })

  it('treats an approved source license case-insensitively in the queue gate', async () => {
    server.use(
      http.get(AMBIGUOUS_URI, () => HttpResponse.json({ cells: [] })),
      http.get(OVERVIEW_URI, () =>
        HttpResponse.json(
          makeOverview({
            source: {
              key: 'BTS_MATCH',
              enabled: true,
              license_status: 'Approved',
            },
            opencellid_source: {
              key: 'OPENCELLID',
              enabled: true,
              license_status: 'APPROVED',
            },
          }),
        ),
      ),
    )

    renderPage()

    expect(
      await screen.findByText(/Brak niejednoznacznych komórek/i),
    ).toBeInTheDocument()
    expect(
      screen.queryByTestId('bts-review-queue-gated'),
    ).not.toBeInTheDocument()
    expect(
      screen.queryByTestId('bts-review-queue-opencellid-gated'),
    ).not.toBeInTheDocument()
  })

  it('shows a neutral state and retries when the overview fails', async () => {
    let overviewCalls = 0
    server.use(
      http.get(AMBIGUOUS_URI, () => HttpResponse.json({ cells: [] })),
      http.get(OVERVIEW_URI, () => {
        overviewCalls += 1
        if (overviewCalls === 1) {
          return HttpResponse.json(
            { error: { code: 'internal', message: 'overview boom' } },
            { status: 500 },
          )
        }
        return HttpResponse.json(makeOverview())
      }),
    )

    const user = userEvent.setup()
    renderPage()

    const notice = await screen.findByTestId(
      'bts-review-queue-overview-error',
    )
    expect(notice).toHaveTextContent(/Nie można ustalić stanu źródła BTS/i)
    expect(notice).toHaveTextContent(
      'Wystąpił błąd serwera. Spróbuj ponownie później.',
    )
    expect(notice).not.toHaveTextContent('overview boom')
    expect(
      screen.queryByText(/Brak niejednoznacznych komórek/i),
    ).not.toBeInTheDocument()

    await user.click(
      within(notice).getByRole('button', { name: 'Spróbuj ponownie' }),
    )

    expect(
      await screen.findByText(/Brak niejednoznacznych komórek/i),
    ).toBeInTheDocument()
    expect(overviewCalls).toBeGreaterThan(1)
  })

  it('shows a not-run notice while the matcher has not run yet', async () => {
    server.use(
      http.get(AMBIGUOUS_URI, () => HttpResponse.json({ cells: [] })),
      http.get(OVERVIEW_URI, () =>
        HttpResponse.json(
          makeOverview({
            worker: {
              worker: 'bts-matcher',
              status: 'UNKNOWN',
              enabled: true,
              has_run: false,
              last_started_at: null,
              last_finished_at: null,
              last_success_at: null,
              last_error: null,
            },
          }),
        ),
      ),
    )

    renderPage()

    const notice = await screen.findByTestId('bts-review-queue-not-run')
    expect(notice).toHaveTextContent(/nie zostało jeszcze uruchomione/i)
    expect(
      within(notice).getByRole('link', { name: 'Przejdź do przeglądu BTS' }),
    ).toHaveAttribute('href', '/admin/bts')
    expect(
      screen.queryByText(/Brak niejednoznacznych komórek/i),
    ).not.toBeInTheDocument()
  })

  it('shows a mapped error state with retry when the queue fails', async () => {
    let failures = 0
    server.use(
      http.get(AMBIGUOUS_URI, () => {
        failures += 1
        if (failures === 1) {
          return HttpResponse.json(
            { error: { code: 'internal', message: 'queue boom raw' } },
            { status: 500 },
          )
        }
        return HttpResponse.json({ cells: [makeCell()] })
      }),
    )

    const user = userEvent.setup()
    renderPage()

    const alert = await screen.findByRole('alert')
    expect(alert).toHaveTextContent(
      'Wystąpił błąd serwera. Spróbuj ponownie później.',
    )
    expect(alert).not.toHaveTextContent('queue boom raw')
    expect(
      screen.queryByText(/Brak niejednoznacznych komórek/i),
    ).not.toBeInTheDocument()

    await user.click(
      within(alert).getByRole('button', { name: 'Spróbuj ponownie' }),
    )
    expect(
      await screen.findByTestId('ambiguous-cell-row'),
    ).toBeInTheDocument()
  })
})
