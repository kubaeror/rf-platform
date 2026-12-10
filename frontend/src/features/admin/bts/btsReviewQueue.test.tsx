import { screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { http, HttpResponse } from 'msw'
import { toast } from 'sonner'
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest'

import { BTS_OPENCELLID_ATTRIBUTION } from '@/features/bts/bts'
import { AdminBtsReviewQueuePage } from '@/routes/AdminBtsReviewQueuePage'
import { server } from '@/test/msw'
import { renderWithProviders } from '@/test/render'
import type {
  BtsAmbiguousCandidate,
  BtsAmbiguousCell,
  BtsMatchOverride,
} from '@/types/api'

vi.mock('sonner', () => ({
  toast: {
    success: vi.fn(),
    error: vi.fn(),
  },
}))

const AMBIGUOUS_URI = '/api/v1/admin/bts/ambiguous'
const OVERRIDES_URI = '/api/v1/admin/bts/overrides'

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
  )
})

afterEach(() => {
  vi.restoreAllMocks()
})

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
  it('lists ambiguous cells with their candidate UKE sites', async () => {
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

    expect(
      await screen.findByRole('heading', {
        name: 'Kolejka BTS (niejednoznaczne komórki)',
      }),
    ).toBeInTheDocument()
    expect(
      screen.getByText(/następnym uruchomieniu matchera BTS/i),
    ).toBeInTheDocument()

    const rows = await screen.findAllByTestId('ambiguous-cell-row')
    expect(rows).toHaveLength(2)

    const first = rows[0]
    expect(
      within(first).getByText(/MCC 260 · MNC 6 · LAC 100 · CID 200/),
    ).toBeInTheDocument()
    expect(within(first).getAllByText('LTE').length).toBeGreaterThan(0)
    expect(within(first).getByText(/próbki: 30/)).toBeInTheDocument()
    expect(within(first).getByText(/zasięg: 500 m/)).toBeInTheDocument()

    const candidates = within(first).getAllByTestId('ambiguous-candidate')
    expect(candidates).toHaveLength(2)
    expect(within(candidates[0]).getByText('Play')).toBeInTheDocument()
    expect(within(candidates[0]).getByText('uke:aaaaaaaaaaaaaaaa')).toBeInTheDocument()
    expect(within(candidates[0]).getByText('25 m')).toBeInTheDocument()
    expect(within(candidates[0]).getByText('PERMIT-A · SITE-A')).toBeInTheDocument()

    expect(
      within(rows[1]).getByText(/Brak kompatybilnych kandydatów UKE/i),
    ).toBeInTheDocument()
  })

  it('shows the exact OpenCelliD CC BY-SA attribution', async () => {
    server.use(
      http.get(AMBIGUOUS_URI, () => HttpResponse.json({ cells: [] })),
    )

    renderPage()

    const attribution = await screen.findByTestId(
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
    expect(
      within(dialog).getByText(/uke:aaaaaaaaaaaaaaaa.*Play.*25 m/s),
    ).toBeInTheDocument()

    await user.click(within(dialog).getByRole('button', { name: 'Połącz z tym BTS' }))
    expect(await screen.findByText('Podaj krótkie uzasadnienie.')).toBeInTheDocument()
    expect(posted).toBeNull()

    await user.type(screen.getByLabelText('Uzasadnienie (wymagane)'), 'korekta po przeglądzie')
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
        name: 'Zostaw komórkę 42 jako OpenCelliD',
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
        name: 'Zostaw komórkę 42 jako OpenCelliD',
      }),
    ).not.toBeInTheDocument()
    expect(
      within(row).queryByText('Kandydaci UKE w promieniu matchera:'),
    ).not.toBeInTheDocument()

    await user.click(
      within(override).getByRole('button', { name: 'Cofnij nadpisanie komórki 42' }),
    )
    const dialog = await screen.findByRole('dialog', {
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
        name: 'Zostaw komórkę 42 jako OpenCelliD',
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
    expect(within(row).getByText('uke:aaaaaaaaaaaaaaaa')).toBeInTheDocument()
    expect(within(row).getByText(/korekta po przeglądzie/)).toBeInTheDocument()

    await user.click(
      within(row).getByRole('button', { name: 'Cofnij nadpisanie BTS 9' }),
    )
    const dialog = await screen.findByRole('dialog', {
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

  it('shows the empty state when the queue is resolved', async () => {
    server.use(
      http.get(AMBIGUOUS_URI, () => HttpResponse.json({ cells: [] })),
    )

    renderPage()

    expect(
      await screen.findByText(/Brak niejednoznacznych komórek/i),
    ).toBeInTheDocument()
  })

  it('shows an error state with retry when the queue fails', async () => {
    let failures = 0
    server.use(
      http.get(AMBIGUOUS_URI, () => {
        failures += 1
        if (failures === 1) {
          return HttpResponse.json(
            { error: { code: 'internal', message: 'boom' } },
            { status: 500 },
          )
        }
        return HttpResponse.json({ cells: [makeCell()] })
      }),
    )

    const user = userEvent.setup()
    renderPage()

    expect(
      await screen.findByText('Nie udało się pobrać kolejki BTS.'),
    ).toBeInTheDocument()

    await user.click(screen.getByRole('button', { name: 'Spróbuj ponownie' }))
    expect(
      await screen.findByTestId('ambiguous-cell-row'),
    ).toBeInTheDocument()
  })
})
