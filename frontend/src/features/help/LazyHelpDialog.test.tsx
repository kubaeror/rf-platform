import { useState, type ComponentProps } from 'react'
import { render, screen, waitFor } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { MemoryRouter } from 'react-router-dom'
import { afterEach, beforeAll, describe, expect, it, vi } from 'vitest'

import { HelpDialog } from './HelpDialog'
import {
  HELP_DIALOG_LOADING_LABEL,
  LazyHelpDialog,
} from './LazyHelpDialog'

beforeAll(() => {
  Element.prototype.hasPointerCapture = () => false
  Element.prototype.setPointerCapture = () => {}
  Element.prototype.releasePointerCapture = () => {}
  Element.prototype.scrollIntoView = () => {}
})

afterEach(() => {
  vi.restoreAllMocks()
})

function renderLazy(
  props: Partial<ComponentProps<typeof LazyHelpDialog>> = {},
) {
  return render(
    <MemoryRouter>
      <LazyHelpDialog open onOpenChange={() => {}} {...props} />
    </MemoryRouter>,
  )
}

describe('LazyHelpDialog', () => {
  it('shows an accessible loading status while the help chunk loads', () => {
    const pending = new Promise<{ default: typeof HelpDialog }>(() => {})
    const { unmount } = renderLazy({ loadDialog: () => pending })

    const status = screen.getByRole('status')
    expect(status).toHaveAttribute('aria-live', 'polite')
    expect(status).toHaveTextContent(HELP_DIALOG_LOADING_LABEL)
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument()

    unmount()
  })

  it('shows a local Polish error with retry and dismiss when the chunk fails', async () => {
    const user = userEvent.setup()
    const consoleError = vi
      .spyOn(console, 'error')
      .mockImplementation(() => {})
    const onOpenChange = vi.fn()
    const loadDialog = vi
      .fn()
      .mockRejectedValueOnce(new Error('chunk failed'))
      .mockResolvedValue({ default: HelpDialog })

    renderLazy({ loadDialog, onOpenChange })

    const alert = await screen.findByRole('alert')
    expect(alert).toHaveTextContent('Nie udało się załadować pomocy.')
    expect(
      screen.getByRole('button', { name: 'Spróbuj ponownie' }),
    ).toBeVisible()
    expect(
      screen.getByRole('button', { name: 'Zamknij' }),
    ).toBeVisible()
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument()

    await user.click(screen.getByRole('button', { name: 'Spróbuj ponownie' }))

    const dialog = await screen.findByRole('dialog', {
      name: 'Pomoc i skróty',
    })
    expect(dialog).toBeInTheDocument()
    expect(loadDialog).toHaveBeenCalledTimes(2)
    expect(screen.queryByRole('alert')).not.toBeInTheDocument()
    consoleError.mockRestore()
  })

  it('retries on reopen after an error instead of showing the stale panel', async () => {
    const user = userEvent.setup()
    vi.spyOn(console, 'error').mockImplementation(() => {})
    const loadDialog = vi
      .fn()
      .mockRejectedValueOnce(new Error('chunk failed'))
      .mockResolvedValue({ default: HelpDialog })

    function ReopenHarness() {
      const [open, setOpen] = useState(true)

      return (
        <MemoryRouter>
          <button type="button" onClick={() => setOpen(true)}>
            Otwórz ponownie
          </button>
          <LazyHelpDialog
            open={open}
            onOpenChange={setOpen}
            loadDialog={loadDialog}
          />
        </MemoryRouter>
      )
    }

    render(<ReopenHarness />)
    expect(await screen.findByRole('alert')).toBeVisible()
    expect(loadDialog).toHaveBeenCalledTimes(1)

    await user.keyboard('{Escape}')
    await waitFor(() => {
      expect(screen.queryByRole('alert')).not.toBeInTheDocument()
    })

    await user.click(screen.getByRole('button', { name: 'Otwórz ponownie' }))

    const dialog = await screen.findByRole('dialog', {
      name: 'Pomoc i skróty',
    })
    expect(dialog).toBeInTheDocument()
    expect(loadDialog).toHaveBeenCalledTimes(2)
    expect(screen.queryByRole('alert')).not.toBeInTheDocument()
  })

  it('offers a reload fallback when the retry hits a cached chunk failure', async () => {
    const user = userEvent.setup()
    vi.spyOn(console, 'error').mockImplementation(() => {})
    const reloadPage = vi.fn()
    const loadDialog = vi.fn().mockRejectedValue(new Error('chunk cached'))

    renderLazy({ loadDialog, reloadPage })

    expect(await screen.findByRole('alert')).toBeVisible()
    await user.click(screen.getByRole('button', { name: 'Spróbuj ponownie' }))
    await waitFor(() => {
      expect(loadDialog).toHaveBeenCalledTimes(2)
    })
    expect(await screen.findByRole('alert')).toBeVisible()

    await user.click(screen.getByRole('button', { name: 'Odśwież stronę' }))
    expect(reloadPage).toHaveBeenCalledTimes(1)
  })

  it('closes the load error through onOpenChange when Zamknij is chosen', async () => {
    const user = userEvent.setup()
    vi.spyOn(console, 'error').mockImplementation(() => {})
    const onOpenChange = vi.fn()

    function DismissHarness() {
      const [open, setOpen] = useState(true)

      return (
        <MemoryRouter>
          <LazyHelpDialog
            open={open}
            onOpenChange={(nextOpen) => {
              onOpenChange(nextOpen)
              setOpen(nextOpen)
            }}
            loadDialog={() => Promise.reject(new Error('chunk failed'))}
          />
        </MemoryRouter>
      )
    }

    render(<DismissHarness />)

    const alert = await screen.findByRole('alert')
    expect(alert).toBeVisible()

    await user.click(screen.getByRole('button', { name: 'Zamknij' }))
    expect(onOpenChange).toHaveBeenCalledWith(false)
    await waitFor(() => {
      expect(screen.queryByRole('alert')).not.toBeInTheDocument()
    })
  })
})
