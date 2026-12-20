import {
  render,
  screen,
  waitFor,
  within,
} from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { afterEach, describe, expect, it, vi } from 'vitest'

import type { BtsSiteSummary } from '@/types/api'

import { BtsTable } from './BtsTable'

const ORANGE_KEY = 'uke:1111111111111111'
const CELL_KEY = 'cell:42'

function makeSite(overrides: Partial<BtsSiteSummary> = {}): BtsSiteSummary {
  return {
    site_key: ORANGE_KEY,
    operator_key: 'orange',
    operator_name: 'Orange',
    match_state: 'MATCHED',
    confidence: 99,
    network_types: ['LTE', 'NR'],
    has_uke: true,
    has_opencellid: true,
    cell_count: 1,
    permit_count: 2,
    status: 'ACTIVE',
    location: { lat: 52.2, lon: 21.0 },
    location_precision: 'UKE_PERMIT',
    location_name: 'Warszawa',
    last_seen_at: '2026-12-08T10:00:00Z',
    licenses: [],
    ...overrides,
  }
}

function makeRect(width: number): DOMRect {
  return {
    x: 0,
    y: 0,
    top: 0,
    left: 0,
    right: width,
    bottom: 300,
    width,
    height: 300,
    toJSON: () => ({}),
  } as DOMRect
}

function installContainerWidth(width: number) {
  vi.spyOn(HTMLElement.prototype, 'getBoundingClientRect').mockImplementation(
    () => makeRect(width),
  )
  class ResizeObserverMock {
    observe() {}
    unobserve() {}
    disconnect() {}
  }
  vi.stubGlobal('ResizeObserver', ResizeObserverMock)
}

afterEach(() => {
  vi.restoreAllMocks()
  vi.unstubAllGlobals()
})

describe('BtsTable mobile cards', () => {
  it.each([360, 390])(
    'renders complete cards at %ipx with accessible, non-nested actions',
    async (width) => {
      installContainerWidth(width)
      const user = userEvent.setup()
      const onOpenDetails = vi.fn()
      const onShowOnMap = vi.fn()
      const site = makeSite()

      render(
        <BtsTable
          sites={[site]}
          onOpenDetails={onOpenDetails}
          onShowOnMap={onShowOnMap}
        />,
      )

      const table = await screen.findByTestId('bts-table')
      const container = table.querySelector('[data-slot="data-table"]')
      expect(container).toHaveAttribute('data-mode', 'cards')
      const card = table.querySelector('[data-slot="data-table-card"]')
      expect(card?.tagName).toBe('LI')
      expect(card).toHaveClass('min-w-0')
      expect(container).toHaveClass('max-w-full')
      expect(card).not.toHaveAttribute('data-clickable')
      expect(
        table.querySelector('[data-slot="data-table-card-trigger"]'),
      ).not.toBeInTheDocument()

      const cardScope = within(card as HTMLElement)
      expect(cardScope.getByText('Orange')).toBeInTheDocument()
      expect(cardScope.getByText(ORANGE_KEY)).toBeInTheDocument()
      expect(cardScope.getByText('Pozwolenia: 2 · Komórki: 1')).toBeInTheDocument()
      expect(cardScope.getByText('LTE')).toBeInTheDocument()
      expect(cardScope.getByText('5G NR')).toBeInTheDocument()
      expect(cardScope.getByText('UKE — pozwolenie')).toBeInTheDocument()
      expect(cardScope.getByText('OpenCelliD — obserwacja')).toBeInTheDocument()
      expect(cardScope.getByText('Połączone')).toBeInTheDocument()
      expect(cardScope.getByText('Aktywna')).toBeInTheDocument()
      expect(cardScope.getByText('Warszawa')).toBeInTheDocument()
      expect(cardScope.getByText('Współrzędne z pozwolenia UKE')).toBeInTheDocument()
      expect(cardScope.getByText('99%')).toBeInTheDocument()

      const actions = cardScope.getByRole('button', { name: 'Szczegóły' })
      const mapButton = cardScope.getByRole('button', {
        name: 'Pokaż na mapie',
      })
      expect(actions).toHaveClass('pointer-coarse:min-h-11')
      expect(mapButton).toHaveClass('pointer-coarse:min-h-11')
      expect(actions.closest('button, a, [role="button"], [role="link"]')).toBe(
        actions,
      )
      expect(mapButton.closest('button, a, [role="button"], [role="link"]')).toBe(
        mapButton,
      )

      const actionRow = actions.closest('[data-slot="data-table-card-actions"]')
      expect(actionRow).toHaveClass('flex-wrap')
      expect(
        card?.querySelector('[data-slot="data-table-card-title"]'),
      ).toHaveClass('min-w-0', 'break-words')
      expect(card?.querySelector('code')).toHaveClass('break-all')

      actions.focus()
      await user.keyboard('{Enter}')
      expect(onOpenDetails).toHaveBeenCalledWith(ORANGE_KEY)

      mapButton.focus()
      await user.keyboard('{Enter}')
      expect(onShowOnMap).toHaveBeenCalledWith(site)
    },
  )

  it('keeps the desktop table at 768px while exposing the same fields and actions', async () => {
    installContainerWidth(768)
    const onOpenDetails = vi.fn()
    const onShowOnMap = vi.fn()
    const site = makeSite()

    render(
      <BtsTable
        sites={[site]}
        onOpenDetails={onOpenDetails}
        onShowOnMap={onShowOnMap}
      />,
    )

    const table = await screen.findByTestId('bts-table')
    await waitFor(() => {
      expect(table.querySelector('[data-slot="data-table"]')).toHaveAttribute(
        'data-mode',
        'table',
      )
    })
    expect(within(table).getByText('Orange')).toBeInTheDocument()
    expect(within(table).getByText(ORANGE_KEY)).toBeInTheDocument()
    expect(within(table).getByText('Połączone')).toBeInTheDocument()
    expect(within(table).getByText('99%')).toBeInTheDocument()
    expect(
      within(table).getByRole('button', { name: 'Pokaż na mapie' }),
    ).toBeInTheDocument()
    expect(
      within(table).getByRole('button', { name: 'Szczegóły' }),
    ).toBeInTheDocument()
  })

  it('disables Pokaż na mapie with a Polish reason when coordinates are missing', async () => {
    installContainerWidth(360)
    const site = makeSite({
      site_key: CELL_KEY,
      operator_key: 'play',
      operator_name: 'Play',
      location: null,
      location_precision: 'UNKNOWN',
      location_name: null,
      match_state: 'OPENCELLID_ONLY',
      has_uke: false,
      status: 'OBSERVED',
    })

    render(
      <BtsTable
        sites={[site]}
        onOpenDetails={vi.fn()}
        onShowOnMap={vi.fn()}
      />,
    )

    const mapButton = await screen.findByRole('button', {
      name: 'Pokaż na mapie',
    })
    expect(mapButton).toBeDisabled()
    expect(mapButton).toHaveAttribute('aria-describedby')
    const reasonId = mapButton.getAttribute('aria-describedby')
    expect(document.getElementById(reasonId ?? '')).toHaveTextContent(
      'Brak współrzędnych — stacja dostępna tylko w szczegółach.',
    )
  })
})
