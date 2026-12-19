import { fireEvent, renderHook } from '@testing-library/react'
import { afterEach, describe, expect, it, vi } from 'vitest'

import { useHelpDialogShortcut } from './useHelpDialogShortcut'

function createButton(label: string): HTMLButtonElement {
  const button = document.createElement('button')
  button.type = 'button'
  button.textContent = label
  document.body.appendChild(button)
  return button
}

afterEach(() => {
  document.body.innerHTML = ''
})

describe('useHelpDialogShortcut', () => {
  it('calls onOpen for plain ? and Shift+? on a non-editable target', () => {
    const onOpen = vi.fn()
    renderHook(() => useHelpDialogShortcut(onOpen))
    const button = createButton('Przycisk')
    button.focus()

    fireEvent.keyDown(button, { key: '?' })
    fireEvent.keyDown(button, { key: '?', shiftKey: true })

    expect(onOpen).toHaveBeenCalledTimes(2)
  })

  it('ignores modifiers and auto-repeat even when focus is not editable', () => {
    const onOpen = vi.fn()
    renderHook(() => useHelpDialogShortcut(onOpen))
    const button = createButton('Przycisk')
    button.focus()
    expect(document.activeElement).toBe(button)

    fireEvent.keyDown(button, { key: '?', ctrlKey: true })
    fireEvent.keyDown(button, { key: '?', metaKey: true })
    fireEvent.keyDown(button, { key: '?', altKey: true })
    fireEvent.keyDown(button, { key: '?', repeat: true })

    expect(onOpen).not.toHaveBeenCalled()

    fireEvent.keyDown(button, { key: '?' })
    expect(onOpen).toHaveBeenCalledTimes(1)
  })

  it('ignores input, textarea, select, and contenteditable targets', () => {
    const onOpen = vi.fn()
    renderHook(() => useHelpDialogShortcut(onOpen))
    const input = document.createElement('input')
    const textarea = document.createElement('textarea')
    const select = document.createElement('select')
    const editor = document.createElement('div')
    editor.setAttribute('contenteditable', 'true')
    document.body.append(input, textarea, select, editor)

    for (const target of [input, textarea, select, editor]) {
      target.focus()
      fireEvent.keyDown(target, { key: '?' })
    }

    expect(onOpen).not.toHaveBeenCalled()
  })

  it('ignores IME composition events carrying ?', () => {
    const onOpen = vi.fn()
    renderHook(() => useHelpDialogShortcut(onOpen))
    const button = createButton('Przycisk')
    button.focus()

    fireEvent.keyDown(button, { key: '?', isComposing: true })
    const legacyImeEvent = new KeyboardEvent('keydown', {
      key: '?',
      bubbles: true,
      cancelable: true,
    })
    Object.defineProperty(legacyImeEvent, 'keyCode', { value: 229 })
    button.dispatchEvent(legacyImeEvent)

    expect(onOpen).not.toHaveBeenCalled()

    fireEvent.keyDown(button, { key: '?' })
    expect(onOpen).toHaveBeenCalledTimes(1)
  })

  it('does not stack help while an open help loading/error marker exists', () => {
    const onOpen = vi.fn()
    renderHook(() => useHelpDialogShortcut(onOpen))
    const button = createButton('Przycisk')
    button.focus()
    const overlay = document.createElement('div')
    overlay.setAttribute('data-help-overlay-open', 'true')
    document.body.appendChild(overlay)

    fireEvent.keyDown(button, { key: '?' })
    expect(onOpen).not.toHaveBeenCalled()

    overlay.remove()
    fireEvent.keyDown(button, { key: '?' })
    expect(onOpen).toHaveBeenCalledTimes(1)
  })

  it.each([
    ['dialog', 'dialog'],
    ['alertdialog', 'alertdialog'],
    ['menu', 'menu'],
    ['listbox', 'listbox'],
  ] as const)(
    'does not stack help while another open %s exists',
    (role, tagRole) => {
      const onOpen = vi.fn()
      renderHook(() => useHelpDialogShortcut(onOpen))
      const button = createButton('Przycisk')
      button.focus()
      const overlay = document.createElement('div')
      overlay.setAttribute('role', tagRole)
      overlay.setAttribute('data-state', 'open')
      overlay.setAttribute('data-testid', role)
      document.body.appendChild(overlay)

      fireEvent.keyDown(button, { key: '?' })
      expect(onOpen).not.toHaveBeenCalled()

      overlay.setAttribute('data-state', 'closed')
      fireEvent.keyDown(button, { key: '?' })
      expect(onOpen).toHaveBeenCalledTimes(1)

      overlay.remove()
      fireEvent.keyDown(button, { key: '?' })
      expect(onOpen).toHaveBeenCalledTimes(2)
    },
  )

  it('removes the keydown listener on unmount', () => {
    const onOpen = vi.fn()
    const { unmount } = renderHook(() => useHelpDialogShortcut(onOpen))
    const button = createButton('Przycisk')
    button.focus()

    fireEvent.keyDown(button, { key: '?' })
    expect(onOpen).toHaveBeenCalledTimes(1)

    unmount()

    fireEvent.keyDown(button, { key: '?' })
    expect(onOpen).toHaveBeenCalledTimes(1)
  })
})
