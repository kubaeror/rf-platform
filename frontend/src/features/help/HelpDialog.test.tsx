import { useState } from 'react'
import {
  render,
  screen,
  waitFor,
  within,
} from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { MemoryRouter, useLocation } from 'react-router-dom'
import { beforeAll, describe, expect, it } from 'vitest'

import { HelpDialog } from './HelpDialog'
import { LazyHelpDialog } from './LazyHelpDialog'

beforeAll(() => {
  Element.prototype.hasPointerCapture = () => false
  Element.prototype.setPointerCapture = () => {}
  Element.prototype.releasePointerCapture = () => {}
  Element.prototype.scrollIntoView = () => {}
})

function LocationProbe() {
  const location = useLocation()

  return (
    <output data-testid="help-location">
      {location.pathname}
      {location.search}
    </output>
  )
}

function HelpHarness() {
  const [open, setOpen] = useState(false)

  return (
    <div>
      <h1>Strona testowa</h1>
      <button type="button" onClick={() => setOpen(true)}>
        Otwórz pomoc
      </button>
      <HelpDialog open={open} onOpenChange={setOpen} />
      <LocationProbe />
    </div>
  )
}

function renderHarness() {
  const user = userEvent.setup()
  const result = render(
    <MemoryRouter initialEntries={['/start']}>
      <HelpHarness />
    </MemoryRouter>,
  )
  return { user, ...result }
}

async function openHelp() {
  const ctx = renderHarness()
  const trigger = screen.getByRole('button', { name: 'Otwórz pomoc' })
  trigger.focus()
  await ctx.user.click(trigger)
  const dialog = await screen.findByRole('dialog', { name: 'Pomoc i skróty' })
  return { ...ctx, trigger, dialog }
}

describe('HelpDialog', () => {
  it('opens with accessible shortcuts, glossary, and help tabs and a visible Polish close button', async () => {
    const { dialog, user } = await openHelp()

    expect(
      within(dialog).getByRole('heading', { level: 2, name: 'Pomoc i skróty' }),
    ).toBeInTheDocument()

    const tabs = within(dialog).getAllByRole('tab')
    expect(tabs.map((tab) => tab.textContent)).toEqual([
      'Skróty klawiszowe',
      'Słowniczek',
      'Pomoc',
    ])
    expect(
      within(dialog).getByRole('tab', { name: 'Skróty klawiszowe' }),
    ).toHaveAttribute('aria-selected', 'true')

    const table = within(dialog).getByRole('table', {
      name: /Skróty klawiszowe w RF Platform/i,
    })
    expect(within(table).getAllByRole('row')).toHaveLength(8)
    expect(Array.from(table.querySelectorAll('kbd')).map((kbd) => kbd.textContent)).toEqual(
      expect.arrayContaining([
        'Ctrl/⌘',
        'K',
        '?',
        'Esc',
        '←',
        '→',
        '↑',
        '↓',
        '+',
        '=',
        '-',
        '_',
        '0',
        'Home',
      ]),
    )
    expect(within(table).getByText('Otwórz wyszukiwanie globalne')).toBeInTheDocument()
    expect(within(table).getByText('Otwórz pomoc i skróty klawiszowe')).toBeInTheDocument()
    expect(within(table).getByText('Przesuń mapę')).toBeInTheDocument()

    const close = within(dialog).getByRole('button', { name: 'Zamknij' })
    expect(close).toBeVisible()
    expect(within(dialog).queryByText('Close')).not.toBeInTheDocument()

    await user.click(close)
    await waitFor(() => {
      expect(screen.queryByRole('dialog')).not.toBeInTheDocument()
    })
  })

  it('filters the glossary by name and definition and shows a no-results state', async () => {
    const { dialog, user } = await openHelp()

    await user.click(within(dialog).getByRole('tab', { name: 'Słowniczek' }))
    expect(
      within(dialog).getByRole('tab', { name: 'Słowniczek' }),
    ).toHaveAttribute('aria-selected', 'true')

    const search = within(dialog).getByRole('searchbox', {
      name: 'Szukaj w słowniczku',
    })
    expect(within(dialog).getByText('ERP / EIRP')).toBeInTheDocument()
    expect(within(dialog).getByText('TERYT')).toBeInTheDocument()
    expect(within(dialog).getByText('5G NR')).toBeInTheDocument()
    expect(
      within(dialog).getByRole('heading', { level: 3, name: 'ERP / EIRP' }),
    ).toBeInTheDocument()

    await user.type(search, 'fresnel')
    expect(within(dialog).getByText('LOS i strefa Fresnela')).toBeInTheDocument()
    expect(within(dialog).queryByText('TERYT')).not.toBeInTheDocument()

    await user.clear(search)
    await user.type(search, 'mimo')
    expect(within(dialog).getByText('5G NR')).toBeInTheDocument()
    expect(within(dialog).queryByText('Lokator Maidenhead')).not.toBeInTheDocument()

    await user.clear(search)
    await user.type(search, 'zupełnie nieznana fraza')
    expect(
      within(dialog).getByRole('status'),
    ).toHaveTextContent('Brak pojęć dla podanej frazy.')
    expect(within(dialog).queryByText('ERP / EIRP')).not.toBeInTheDocument()

    await user.clear(search)
    expect(within(dialog).getByText('ERP / EIRP')).toBeInTheDocument()
  })

  it('renders safe internal help links and closes the dialog when a link is chosen', async () => {
    const { dialog, user } = await openHelp()

    await user.click(within(dialog).getByRole('tab', { name: 'Pomoc' }))

    const expectedLinks: Array<[string, string]> = [
      ['O platformie', '/about'],
      ['RODO i prywatność', '/about?sekcja=rodo'],
      ['Zrzut danych', '/export'],
      ['Polityka eksportu danych', '/export/policy'],
      ['Mapa', '/map'],
      ['Narzędzia RF', '/tools'],
      ['Co nowego', '/changelog'],
    ]

    for (const [name, href] of expectedLinks) {
      expect(
        within(dialog).getByRole('link', { name }),
        name,
      ).toHaveAttribute('href', href)
    }
    expect(
      Array.from(dialog.querySelectorAll('a[href^="javascript:"]')),
    ).toHaveLength(0)

    await user.click(within(dialog).getByRole('link', { name: 'Polityka eksportu danych' }))
    await waitFor(() => {
      expect(screen.queryByRole('dialog')).not.toBeInTheDocument()
    })
    expect(screen.getByTestId('help-location')).toHaveTextContent(
      '/export/policy',
    )
  })

  it('closes with Escape and restores focus to the trigger', async () => {
    const { dialog, user, trigger } = await openHelp()

    expect(
      within(dialog).getByRole('tab', { name: 'Skróty klawiszowe' }),
    ).toBeInTheDocument()
    await user.keyboard('{Escape}')

    await waitFor(() => {
      expect(screen.queryByRole('dialog')).not.toBeInTheDocument()
    })
    await waitFor(() => {
      expect(trigger).toHaveFocus()
    })
  })

  it('can open on the glossary tab and resets to it on reopen', async () => {
    const user = userEvent.setup()

    function InitialTabHarness() {
      const [open, setOpen] = useState(false)
      return (
        <div>
          <h1>Strona testowa</h1>
          <button type="button" onClick={() => setOpen(true)}>
            Otwórz słowniczek
          </button>
          <HelpDialog
            open={open}
            onOpenChange={setOpen}
            initialTab="glossary"
          />
        </div>
      )
    }

    render(
      <MemoryRouter>
        <InitialTabHarness />
      </MemoryRouter>,
    )

    await user.click(screen.getByRole('button', { name: 'Otwórz słowniczek' }))
    let dialog = await screen.findByRole('dialog', { name: 'Pomoc i skróty' })
    expect(
      within(dialog).getByRole('tab', { name: 'Słowniczek' }),
    ).toHaveAttribute('aria-selected', 'true')

    await user.click(within(dialog).getByRole('tab', { name: 'Pomoc' }))
    expect(
      within(dialog).getByRole('tab', { name: 'Pomoc' }),
    ).toHaveAttribute('aria-selected', 'true')

    await user.keyboard('{Escape}')
    await waitFor(() => {
      expect(screen.queryByRole('dialog')).not.toBeInTheDocument()
    })

    await user.click(screen.getByRole('button', { name: 'Otwórz słowniczek' }))
    dialog = await screen.findByRole('dialog', { name: 'Pomoc i skróty' })
    expect(
      within(dialog).getByRole('tab', { name: 'Słowniczek' }),
    ).toHaveAttribute('aria-selected', 'true')
  })

  it('loads through the lazy wrapper', async () => {
    render(
      <MemoryRouter>
        <div>
          <h1>Strona testowa</h1>
          <LazyHelpDialog open onOpenChange={() => {}} />
        </div>
      </MemoryRouter>,
    )

    const dialog = await screen.findByRole('dialog', {
      name: 'Pomoc i skróty',
    })
    expect(dialog).toBeInTheDocument()
    expect(
      within(dialog).getByRole('tab', { name: 'Skróty klawiszowe' }),
    ).toHaveAttribute('aria-selected', 'true')
  })

  it('unmounting while the dialog is open removes the portal, modal hiding, and focus trap', async () => {
    const { unmount, dialog } = await openHelp()
    const pageRoot = document
      .querySelector('h1')!
      .closest('[aria-hidden="true"]')

    expect(dialog).toBeInTheDocument()
    expect(document.querySelector('[data-slot="dialog-content"]')).not.toBeNull()
    expect(document.querySelector('[data-slot="dialog-overlay"]')).not.toBeNull()
    expect(pageRoot).not.toBeNull()
    expect(document.body).toHaveAttribute('data-scroll-locked', '1')
    expect(document.body.style.pointerEvents).toBe('none')

    unmount()

    expect(screen.queryByRole('dialog')).not.toBeInTheDocument()
    expect(document.querySelector('[data-slot="dialog-content"]')).toBeNull()
    expect(document.querySelector('[data-slot="dialog-overlay"]')).toBeNull()
    expect(pageRoot).not.toHaveAttribute('aria-hidden', 'true')
    expect(document.body).not.toHaveAttribute('data-scroll-locked')
    expect(document.body.style.pointerEvents).not.toBe('none')

    const outside = document.createElement('button')
    outside.type = 'button'
    outside.textContent = 'Poza dialogiem'
    document.body.appendChild(outside)
    outside.focus()
    expect(outside).toHaveFocus()
    outside.remove()
  })
})
