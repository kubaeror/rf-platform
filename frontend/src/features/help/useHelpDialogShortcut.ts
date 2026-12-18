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

/**
 * Register the global `?` shortcut that opens help. Typing in form controls
 * or contenteditable elements is never intercepted, and combinations with
 * Ctrl/Cmd/Alt are ignored (Shift is allowed because `?` usually needs it).
 */
export function useHelpDialogShortcut(onOpen: () => void): void {
  useEffect(() => {
    function handleKeyDown(event: globalThis.KeyboardEvent) {
      if (
        event.key !== '?' ||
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
        isEditableHelpShortcutTarget(activeElement)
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
