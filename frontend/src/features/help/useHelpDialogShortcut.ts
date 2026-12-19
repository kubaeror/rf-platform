import { useEffect } from 'react'

/** True for focused elements that accept text or option input. */
export function isEditableHelpShortcutTarget(
  target: EventTarget | null,
): boolean {
  if (!(target instanceof HTMLElement)) {
    return false
  }

  if (
    target.tagName === 'INPUT' ||
    target.tagName === 'TEXTAREA' ||
    target.tagName === 'SELECT'
  ) {
    return true
  }

  if (target.isContentEditable) {
    return true
  }

  return Boolean(
    target.closest('[contenteditable="true"], [contenteditable=""]'),
  )
}

export const HELP_OVERLAY_OPEN_SELECTOR = '[data-help-overlay-open="true"]'

const OPEN_OVERLAY_SELECTOR = [
  '[role="dialog"][data-state="open"]',
  '[role="alertdialog"][data-state="open"]',
  '[role="menu"][data-state="open"]',
  '[role="listbox"][data-state="open"]',
  HELP_OVERLAY_OPEN_SELECTOR,
].join(', ')

/** True when a Radix dialog, alert dialog, menu, or listbox is already open. */
export function hasOpenHelpOverlay(): boolean {
  if (typeof document === 'undefined') {
    return false
  }

  return Boolean(document.querySelector(OPEN_OVERLAY_SELECTOR))
}

/**
 * Register the global `?` shortcut that opens help. Typing in form controls
 * or contenteditable elements is never intercepted, combinations with
 * Ctrl/Cmd/Alt, auto-repeat and IME composition are ignored (Shift is allowed
 * because `?` usually needs it), and pressing `?` while another dialog, alert
 * dialog, menu, listbox, or help loading/error panel is open is ignored so
 * help never stacks over an active overlay.
 */
export function useHelpDialogShortcut(onOpen: () => void): void {
  useEffect(() => {
    function handleKeyDown(event: globalThis.KeyboardEvent) {
      if (
        event.key !== '?' ||
        event.isComposing ||
        event.keyCode === 229 ||
        event.ctrlKey ||
        event.metaKey ||
        event.altKey ||
        event.repeat ||
        event.defaultPrevented
      ) {
        return
      }

      const activeElement =
        typeof document !== 'undefined' ? document.activeElement : null

      if (
        isEditableHelpShortcutTarget(event.target) ||
        isEditableHelpShortcutTarget(activeElement) ||
        hasOpenHelpOverlay()
      ) {
        return
      }

      event.preventDefault()
      onOpen()
    }

    window.addEventListener('keydown', handleKeyDown)
    return () => {
      window.removeEventListener('keydown', handleKeyDown)
    }
  }, [onOpen])
}
