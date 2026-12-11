import { screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { http, HttpResponse } from 'msw'
import { toast } from 'sonner'
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest'

import { AdminBtsOperatorAliasesPage } from '@/routes/AdminBtsOperatorAliasesPage'
import { server } from '@/test/msw'
import { renderWithProviders } from '@/test/render'
import type { BtsOperatorAlias } from '@/types/api'

vi.mock('sonner', () => ({
  toast: {
    success: vi.fn(),
    error: vi.fn(),
  },
}))

const LIST_URI = '/api/v1/admin/bts/operator-aliases'

beforeAll(() => {
  // Radix Dialog uses pointer-capture and scroll APIs that jsdom lacks.
  Element.prototype.hasPointerCapture = () => false
  Element.prototype.setPointerCapture = () => {}
  Element.prototype.releasePointerCapture = () => {}
  Element.prototype.scrollIntoView = () => {}
})

beforeEach(() => {
  vi.clearAllMocks()
})

afterEach(() => {
  vi.restoreAllMocks()
})

function makeAlias(
  overrides: Partial<BtsOperatorAlias> = {},
): BtsOperatorAlias {
  return {
    mcc: 260,
    mnc: 9,
    operator_key: 'orange',
    operator_name: 'Orange Polska',
    source_key: 'ADMIN',
    is_active: true,
    created_by: 'admin-1',
    created_at: '2026-12-01T10:00:00Z',
    updated_at: '2026-12-01T10:00:00Z',
    ...overrides,
  }
}

function listHandler(aliases: () => BtsOperatorAlias[]) {
  return http.get(LIST_URI, () => HttpResponse.json({ aliases: aliases() }))
}

function renderPage() {
  return renderWithProviders(<AdminBtsOperatorAliasesPage />, {
    route: '/admin/bts/operator-aliases',
  })
}

async function chooseOperator(
  user: ReturnType<typeof userEvent.setup>,
  operator: string,
) {
  await user.click(screen.getByRole('combobox', { name: 'Operator' }))
  await user.click(await screen.findByRole('option', { name: operator }))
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

describe('AdminBtsOperatorAliasesPage', () => {
  it('lists every alias with its MCC/MNC, operator, and status', async () => {
    server.use(
      listHandler(() => [
        makeAlias(),
        makeAlias({
          mnc: 1,
          operator_key: 'plus',
          operator_name: null,
          is_active: false,
        }),
      ]),
    )

    renderPage()

    expect(
      await screen.findByRole('heading', { name: 'Aliasy MNC/operatorów' }),
    ).toBeInTheDocument()
    expect(
      screen.getByText(/następnym uruchomieniu matchera BTS/i),
    ).toBeInTheDocument()

    const table = await screen.findByTestId('operator-aliases-table')
    expect(table).toBeInTheDocument()
    for (const column of [
      'MCC',
      'MNC',
      'Operator',
      'Nazwa operatora',
      'Status',
      'Aktualizacja',
      'Akcje',
    ]) {
      expect(
        screen.getByRole('columnheader', { name: column }),
      ).toBeInTheDocument()
    }

    const rows = screen.getAllByTestId('operator-alias-row')
    expect(rows).toHaveLength(2)

    expect(within(rows[0]).getByText('260')).toBeInTheDocument()
    expect(within(rows[0]).getByText('9')).toBeInTheDocument()
    expect(within(rows[0]).getByText('Orange')).toBeInTheDocument()
    expect(within(rows[0]).getByText('Orange Polska')).toBeInTheDocument()
    expect(within(rows[0]).getByText('Aktywny')).toBeInTheDocument()

    expect(within(rows[1]).getByText('1')).toBeInTheDocument()
    expect(within(rows[1]).getByText('Plus')).toBeInTheDocument()
    expect(within(rows[1]).getByText('Nieaktywny')).toBeInTheDocument()
    expect(within(rows[1]).getByText('—')).toBeInTheDocument()
  })

  it('notes the MCC 260 matcher scope and marks a non-260 alias as not applied', async () => {
    server.use(
      listHandler(() => [
        makeAlias(),
        makeAlias({ mcc: 262, mnc: 1, operator_key: 'plus' }),
      ]),
    )

    renderPage()

    expect(
      await screen.findByText(/Matcher stosuje wyłącznie aliasy z MCC\s+260/),
    ).toBeInTheDocument()

    const rows = await screen.findAllByTestId('operator-alias-row')
    expect(rows).toHaveLength(2)
    expect(
      within(rows[0]).queryByText(/Nie stosowany przez matcher/),
    ).not.toBeInTheDocument()
    expect(
      within(rows[1]).getByText(/Nie stosowany przez matcher/),
    ).toBeInTheDocument()
    expect(within(rows[1]).getByText('262')).toBeInTheDocument()
  })

  it('shows the empty state and validates the create form before posting', async () => {
    let aliases: BtsOperatorAlias[] = []
    let getCount = 0
    let posted: unknown = null

    server.use(
      http.get(LIST_URI, () => {
        getCount += 1
        return HttpResponse.json({ aliases })
      }),
      http.post(LIST_URI, async ({ request }) => {
        posted = await request.json()
        aliases = [
          makeAlias({
            operator_key: 'orange',
            operator_name: 'Orange Polska',
          }),
        ]
        return HttpResponse.json(aliases[0], { status: 201 })
      }),
    )

    const user = userEvent.setup()
    renderPage()

    expect(
      await screen.findByText(/Brak aliasów MNC/i),
    ).toBeInTheDocument()

    await user.click(screen.getByRole('button', { name: 'Dodaj alias' }))
    expect(
      await screen.findByRole('dialog', { name: 'Nowy alias MNC' }),
    ).toBeInTheDocument()

    await clearAndType(user, 'MNC', '')
    await user.click(screen.getByRole('button', { name: 'Zapisz alias' }))
    expect(await screen.findByText('MNC jest wymagane.')).toBeInTheDocument()
    expect(posted).toBeNull()

    await user.type(screen.getByLabelText('MNC'), '1000')
    await user.click(screen.getByRole('button', { name: 'Zapisz alias' }))
    expect(
      await screen.findByText('MNC musi być liczbą od 0 do 999.'),
    ).toBeInTheDocument()
    expect(posted).toBeNull()

    await clearAndType(user, 'MNC', '9')
    await chooseOperator(user, 'Orange')
    await user.type(
      screen.getByLabelText('Nazwa operatora (opcjonalnie)'),
      'Orange Polska',
    )

    const initialGets = getCount
    await user.click(screen.getByRole('button', { name: 'Zapisz alias' }))

    await waitFor(() => {
      expect(posted).toEqual({
        mcc: 260,
        mnc: 9,
        operator_key: 'orange',
        operator_name: 'Orange Polska',
        is_active: true,
      })
    })
    await waitFor(() => expect(getCount).toBeGreaterThan(initialGets))
    await waitFor(() => {
      expect(screen.queryByRole('dialog')).not.toBeInTheDocument()
    })
    expect(toast.success).toHaveBeenCalled()
  })

  it('edits, deactivates, and deletes an alias with query invalidation', async () => {
    let aliases = [makeAlias()]
    let getCount = 0
    const patches: unknown[] = []
    let deleted = false

    server.use(
      http.get(LIST_URI, () => {
        getCount += 1
        return HttpResponse.json({ aliases })
      }),
      http.patch(`${LIST_URI}/:mcc/:mnc`, async ({ request }) => {
        const body = (await request.json()) as Record<string, unknown>
        patches.push(body)
        aliases = aliases.map((alias) => ({
          ...alias,
          ...(typeof body.operator_key === 'string'
            ? { operator_key: body.operator_key as BtsOperatorAlias['operator_key'] }
            : {}),
          ...(body.operator_name === null ||
          typeof body.operator_name === 'string'
            ? { operator_name: body.operator_name as string | null }
            : {}),
          ...(typeof body.is_active === 'boolean'
            ? { is_active: body.is_active }
            : {}),
        }))
        return HttpResponse.json(aliases[0])
      }),
      http.delete(`${LIST_URI}/:mcc/:mnc`, () => {
        deleted = true
        aliases = []
        return new HttpResponse(null, { status: 204 })
      }),
    )

    const user = userEvent.setup()
    renderPage()

    const row = await screen.findByTestId('operator-alias-row')

    await user.click(
      within(row).getByRole('button', { name: 'Edytuj alias 260/9' }),
    )
    expect(
      await screen.findByRole('dialog', { name: 'Edytuj alias MNC' }),
    ).toBeInTheDocument()

    await chooseOperator(user, 'Play')
    await clearAndType(
      user,
      'Nazwa operatora (opcjonalnie)',
      'P4 sp. z o.o.',
    )

    const initialGets = getCount
    await user.click(screen.getByRole('button', { name: 'Zapisz alias' }))
    await waitFor(() => {
      expect(patches[0]).toEqual({
        operator_key: 'play',
        operator_name: 'P4 sp. z o.o.',
        is_active: true,
      })
    })
    await waitFor(() => expect(getCount).toBeGreaterThan(initialGets))
    expect(await screen.findByText('P4 sp. z o.o.')).toBeInTheDocument()

    const updatedRow = screen.getByTestId('operator-alias-row')
    await user.click(
      within(updatedRow).getByRole('button', {
        name: 'Dezaktywuj alias 260/9',
      }),
    )
    await waitFor(() => {
      expect(patches[1]).toEqual({ is_active: false })
    })
    await waitFor(() => {
      expect(screen.getByText('Nieaktywny')).toBeInTheDocument()
    })

    const inactiveRow = screen.getByTestId('operator-alias-row')
    await user.click(
      within(inactiveRow).getByRole('button', { name: 'Usuń alias 260/9' }),
    )
    const dialog = await screen.findByRole('dialog', {
      name: 'Usuń alias MNC',
    })
    await user.click(within(dialog).getByRole('button', { name: 'Usuń alias' }))

    await waitFor(() => expect(deleted).toBe(true))
    await waitFor(() => {
      expect(screen.queryByTestId('operator-alias-row')).not.toBeInTheDocument()
    })
    expect(toast.success).toHaveBeenCalled()
  })

  it('shows an error state with retry when the list fails', async () => {
    server.use(
      http.get(LIST_URI, () =>
        HttpResponse.json(
          { error: { code: 'internal', message: 'boom' } },
          { status: 500 },
        ),
      ),
    )

    renderPage()

    expect(
      await screen.findByText('Nie udało się pobrać aliasów MNC.'),
    ).toBeInTheDocument()
    expect(
      screen.getByRole('button', { name: 'Spróbuj ponownie' }),
    ).toBeInTheDocument()
  })
})
