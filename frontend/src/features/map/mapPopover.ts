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
 * - top: below the top-left map controls on narrow screens (11rem), below the
 *   search button once the panel no longer overlaps the left controls (md);
 * - bottom: above the mobile time-travel pill and 56px bottom nav (12rem),
 *   above the single-row time-travel pill on tablet (sm), and above the
 *   desktop time-travel pill once the bottom nav hides (lg).
 */
export const MAP_POPOVER_SAFE_AREA_CLASS =
  'pointer-events-none absolute inset-x-3 top-[11rem] bottom-[calc(12rem+env(safe-area-inset-bottom))] z-40 flex items-end justify-end sm:bottom-[calc(9.5rem+env(safe-area-inset-bottom))] md:top-[7rem] lg:bottom-[4.75rem]'

/** Scrollable popover panel; the header and close button stay visible. */
export const MAP_POPOVER_PANEL_CLASS =
  'pointer-events-auto flex max-h-full min-h-0 w-[22rem] max-w-full flex-col gap-3 overflow-hidden rounded-lg border border-border bg-card/95 p-3 shadow-lg'

/** Scroll region for the popover body below its fixed header. */
export const MAP_POPOVER_BODY_CLASS =
  'flex min-h-0 min-w-0 flex-1 flex-col gap-3 overflow-x-hidden overflow-y-auto'
