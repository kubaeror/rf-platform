import { fireEvent, render, screen, waitFor } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { useState } from 'react'
import { describe, expect, it, vi } from 'vitest'

import { useMapPopoverBehavior } from './mapPopover'

function PopoverHarness({
  activeKey,
  onClose,
}: {
  activeKey: string | null
  onClose: () => void
}) {
  const { popoverRef, closeButtonRef } = useMapPopoverBehavior({
    activeKey,
    onClose,
  })

  if (activeKey === null) {
    return null
  }

  return (
    <div ref={popoverRef} role="dialog" aria-label="Testowy popover">
      <button ref={closeButtonRef} type="button" onClick={onClose}>
        Zamknij szczegóły
      </button>
    </div>
  )
}

function FocusHarness({ onClose }: { onClose: () => void }) {
  const [activeKey, setActiveKey] = useState<string | null>(null)

  return (
    <>
      <button type="button" onClick={() => setActiveKey('trigger')}>
        Otwórz popover
      </button>
      {activeKey ? (
        <PopoverHarness
          activeKey={activeKey}
          onClose={() => {
            setActiveKey(null)
            onClose()
          }}
        />
      ) : null}
    </>
  )
}

describe('useMapPopoverBehavior', () => {
  it('focuses the close button and restores focus to the trigger on unmount', async () => {
    const user = userEvent.setup()
    const onClose = vi.fn()

    render(<FocusHarness onClose={onClose} />)

    const trigger = screen.getByRole('button', { name: 'Otwórz popover' })
    await user.click(trigger)

    expect(
      screen.getByRole('button', { name: 'Zamknij szczegóły' }),
    ).toHaveFocus()

    await user.keyboard('{Escape}')

    expect(onClose).toHaveBeenCalledTimes(1)
    await waitFor(() => {
      expect(trigger).toHaveFocus()
    })
  })

  it('always uses the latest onClose callback for Escape', () => {
    const firstOnClose = vi.fn()
    const secondOnClose = vi.fn()
    const { rerender } = render(
      <PopoverHarness activeKey="first" onClose={firstOnClose} />,
    )

    rerender(<PopoverHarness activeKey="first" onClose={secondOnClose} />)
    fireEvent.keyDown(document, { key: 'Escape' })

    expect(firstOnClose).not.toHaveBeenCalled()
    expect(secondOnClose).toHaveBeenCalledTimes(1)
  })

  it('does not close on Escape when another handler already prevented it', () => {
    const onClose = vi.fn()
    render(<PopoverHarness activeKey="first" onClose={onClose} />)

    const event = new KeyboardEvent('keydown', {
      key: 'Escape',
      bubbles: true,
      cancelable: true,
    })
    event.preventDefault()
    document.dispatchEvent(event)

    expect(onClose).not.toHaveBeenCalled()
  })

  it('leaves focus and Escape to an open modal sheet', () => {
    const onClose = vi.fn()
    const trigger = document.createElement('button')
    trigger.textContent = 'Trigger'
    document.body.appendChild(trigger)
    trigger.focus()

    const sheet = document.createElement('div')
    sheet.dataset.slot = 'sheet-content'
    sheet.dataset.state = 'open'
    document.body.appendChild(sheet)

    render(<PopoverHarness activeKey="first" onClose={onClose} />)

    expect(
      screen.getByRole('button', { name: 'Zamknij szczegóły' }),
    ).not.toHaveFocus()

    fireEvent.keyDown(document, { key: 'Escape' })
    expect(onClose).not.toHaveBeenCalled()

    sheet.remove()
    trigger.remove()
  })

  it('stays inactive while activeKey is null', () => {
    const onClose = vi.fn()
    const { rerender } = render(
      <PopoverHarness activeKey={null} onClose={onClose} />,
    )

    fireEvent.keyDown(document, { key: 'Escape' })
    expect(onClose).not.toHaveBeenCalled()

    rerender(<PopoverHarness activeKey="first" onClose={onClose} />)
    fireEvent.keyDown(document, { key: 'Escape' })
    expect(onClose).toHaveBeenCalledTimes(1)
  })
})
