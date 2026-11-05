export interface EffectiveLocation {
  pathname: string
  search: string
  hash: string
}

interface RouterLocationLike {
  pathname: string
  search: string
  hash: string
}

/**
 * Prefer the live address bar for the current route. `useAsOfUrl` and
 * `useDeepLink` write with `history.replaceState`, which React Router does not
 * observe; the router snapshot can therefore lag behind `window.location`.
 *
 * `MemoryRouter` tests never sync `window.location`, so the router value is
 * used whenever the pathnames differ (or there is no window).
 */
export function effectiveLocation(
  routerLocation: RouterLocationLike,
): EffectiveLocation {
  if (typeof window === 'undefined') {
    return {
      pathname: routerLocation.pathname,
      search: routerLocation.search,
      hash: routerLocation.hash,
    }
  }

  const liveLocation = window.location

  if (liveLocation.pathname !== routerLocation.pathname) {
    return {
      pathname: routerLocation.pathname,
      search: routerLocation.search,
      hash: routerLocation.hash,
    }
  }

  return {
    pathname: liveLocation.pathname,
    search: liveLocation.search,
    hash: liveLocation.hash,
  }
}
