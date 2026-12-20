import { useEffect, useLayoutEffect, useRef, type RefObject } from 'react'

/**
 * Shared safe-area layout for map detail popovers.
 *
 * The wrapper reserves the regions owned by the fixed MapShell chrome so the
 * panel never sits underneath the header/search controls, top-left map
 * controls, mobile bottom navigation or the time-travel pill at any supported
 * viewport. It spans the remaining area and anchors the panel to its bottom
 * right corner (with a 352px cap on wider screens).
 *
 * Vertical reservations:
 * - top: below the stacked top-left map controls on narrow screens (17.5rem,
 *   including the wrapped header-side controls and coarse-pointer 44px tool
 *   buttons), then below the search button once the panel no longer overlaps
 *   the left controls (lg);
 * - bottom: above the mobile time-travel pill and 56px bottom nav (12rem),
 *   above the single-row time-travel pill on tablet (sm), and above the
 *   desktop time-travel pill once the bottom nav hides (lg).
 */
export const MAP_POPOVER_SAFE_AREA_CLASS =
  'pointer-events-none absolute inset-x-3 top-[17.5rem] bottom-[calc(12rem+env(safe-area-inset-bottom))] z-40 flex items-end justify-end sm:bottom-[calc(9.5rem+env(safe-area-inset-bottom))] lg:top-[7rem] lg:bottom-[4.75rem]'

/** Scrollable popover panel; the header and close button stay visible. */
export const MAP_POPOVER_PANEL_CLASS =
  'pointer-events-auto flex max-h-full min-h-0 w-[22rem] max-w-full flex-col gap-3 overflow-hidden rounded-lg border border-border bg-card/95 p-3 shadow-lg'

/** Scroll region for the popover body below its fixed header. */
export const MAP_POPOVER_BODY_CLASS =
  'flex min-h-0 min-w-0 flex-1 flex-col gap-3 overflow-x-hidden overflow-y-auto'

/** Selector for a Radix modal Sheet currently owning focus and Escape. */
export const MAP_POPOVER_OPEN_SHEET_SELECTOR =
  '[data-slot="sheet-content"][data-state="open"]'

export interface MapPopoverBehaviorOptions {
  /**
   * Changes when the popover target changes. `null` keeps the behavior
   * inactive (no Escape listener and no focus handling).
   */
  activeKey: string | null
  onClose: () => void
}

export interface MapPopoverBehavior {
  popoverRef: RefObject<HTMLDivElement | null>
  closeButtonRef: RefObject<HTMLButtonElement | null>
}

/**
 * Shared focus, Escape, focus-restore and latest-callback behavior for the BTS
 * and live detail popovers.
 *
 * - Focus moves to the close button whenever the popover becomes active,
 *   unless a modal Sheet is still open (the Sheet owns focus until it closes).
 * - Switching the active target refreshes the remembered trigger only when
 *   focus is outside the popover, so restoring focus returns to the most
 *   recent trigger instead of the first target that opened it.
 * - Escape closes the popover using the latest `onClose`, but never steals
 *   Escape from an open modal Sheet or an already-handled event.
 * - Unmount restores focus to the remembered trigger when it is still
 *   connected.
 */
export function useMapPopoverBehavior({
  activeKey,
  onClose,
}: MapPopoverBehaviorOptions): MapPopoverBehavior {
  const popoverRef = useRef<HTMLDivElement>(null)
  const closeButtonRef = useRef<HTMLButtonElement>(null)
  const previousFocusRef = useRef<HTMLElement | null>(null)
  const onCloseRef = useRef(onClose)

  // Sync before paint so the document Escape listener (installed in a later
  // effect) always calls the callback from the most recent render.
  useLayoutEffect(() => {
    onCloseRef.current = onClose
  }, [onClose])

  // Restore focus only when the popover unmounts. Switching the selected
  // target updates the trigger ref below, so it does not send focus back to
  // the first target that opened the popover.
  useEffect(() => {
    return () => {
      const previous = previousFocusRef.current
      if (previous?.isConnected) {
        previous.focus()
      }
    }
  }, [])

  useEffect(() => {
    if (activeKey === null) {
      return
    }

    const active = document.activeElement
    if (
      active instanceof HTMLElement &&
      !popoverRef.current?.contains(active)
    ) {
      previousFocusRef.current = active
    }

    // Do not pull focus out of a modal Sheet while it is still open.
    if (!document.querySelector(MAP_POPOVER_OPEN_SHEET_SELECTOR)) {
      closeButtonRef.current?.focus()
    }
  }, [activeKey])

  useEffect(() => {
    if (activeKey === null) {
      return
    }

    const handleKeyDown = (event: KeyboardEvent) => {
      if (event.key !== 'Escape' || event.defaultPrevented) {
        return
      }

      // Let an open modal Sheet consume its own Escape first.
      if (document.querySelector(MAP_POPOVER_OPEN_SHEET_SELECTOR)) {
        return
      }

      event.preventDefault()
      onCloseRef.current()
    }

    document.addEventListener('keydown', handleKeyDown)
    return () => document.removeEventListener('keydown', handleKeyDown)
  }, [activeKey])

  return { popoverRef, closeButtonRef }
}
