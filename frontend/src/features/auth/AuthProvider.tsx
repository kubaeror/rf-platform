import { createContext, useCallback, useEffect, useMemo, useRef } from 'react'
import type { ReactNode } from 'react'
import { useQuery, useQueryClient } from '@tanstack/react-query'
import { useLocation, useNavigate } from 'react-router-dom'

import { ApiError, apiFetch, UNAUTHORIZED_EVENT } from '@/lib/api'
import { effectiveLocation } from '@/lib/url'
import { stripDeepLinkParams } from '@/features/time/useDeepLink'
import { useUiStore } from '@/stores/ui'
import type { AuthUser, LoginResponse, MeResponse } from '@/types/api'

export const ME_QUERY_KEY = ['me'] as const

export interface AuthContextValue {
  user: AuthUser | null
  isLoading: boolean
  isError: boolean
  refetch: () => Promise<void>
  login: (username: string, password: string) => Promise<void>
  logout: () => Promise<void>
}

function isUnauthorizedError(error: unknown): boolean {
  return error instanceof ApiError && error.status === 401
}

export const AuthContext = createContext<AuthContextValue | null>(null)

export function AuthProvider({ children }: { children: ReactNode }) {
  const queryClient = useQueryClient()
  const location = useLocation()
  const navigate = useNavigate()
  // Keep the latest router location without making the stable cleanup callback
  // depend on it (and without reading a stale closure from a logout handler).
  const locationRef = useRef(location)

  useEffect(() => {
    locationRef.current = location
  }, [location])

  const meQuery = useQuery<MeResponse | null>({
    queryKey: ME_QUERY_KEY,
    queryFn: () => apiFetch<MeResponse>('/api/v1/auth/me'),
    retry: false,
  })

  /**
   * Drop every cached payload from the previous session while keeping the
   * `me` query itself so the auth state can settle to "logged out" without a
   * refetch. Without this, a new login could briefly paint the old user's
   * stations, scans, or admin rows. The client-only UI state is reset too, so
   * the next session starts from the default date, panel, selection, overlays,
   * filters, map view, and tool state instead of the previous user's.
   */
  const resetSessionCache = useCallback(
    (clearDeepLink = true) => {
      void queryClient.cancelQueries()
      queryClient.removeQueries({
        predicate: (query) => query.queryKey[0] !== ME_QUERY_KEY[0],
      })
      queryClient.setQueryData(ME_QUERY_KEY, null)
      useUiStore.getState().resetUiState()

      if (!clearDeepLink) {
        return
      }

      // Drop the previous session's selection and camera from the URL as well,
      // otherwise the login redirect's `returnTo` would reopen them. `as_of` is
      // owned by its own hook and is left untouched.
      //
      // `useAsOfUrl` and `useDeepLink` write through `window.history`, which
      // React Router does not observe. Read the live address bar whenever it
      // still describes the current route so those direct writes are not
      // resurrected (or lost) from the router's stale snapshot. MemoryRouter
      // tests do not sync `window.location`, so fall back to the router there.
      const routerLocation = locationRef.current
      const liveLocation =
        typeof window === 'undefined' ? null : window.location
      const liveIsAuthoritative =
        liveLocation !== null &&
        liveLocation.pathname === routerLocation.pathname
      const { pathname, search, hash } = effectiveLocation(routerLocation)

      const nextSearch = stripDeepLinkParams(search)
      const nextLocation = `${pathname}${
        nextSearch ? `?${nextSearch}` : ''
      }${hash}`

      // Compare against the router's snapshot, not the live URL: a direct
      // `replaceState` may already have cleaned (or extended) `window.location`
      // while React Router still holds the old entry. `returnTo` is built from
      // the router location, so the two must be resynchronized even when the
      // live URL is already the intended target.
      const routerLocationHref = `${routerLocation.pathname}${routerLocation.search}${routerLocation.hash}`
      const liveHref =
        liveIsAuthoritative && liveLocation !== null
          ? `${liveLocation.pathname}${liveLocation.search}${liveLocation.hash}`
          : null
      const needsLiveCleanup = liveHref !== null && liveHref !== nextLocation
      const needsRouterResync = nextLocation !== routerLocationHref
      const needsCleanup = needsLiveCleanup || needsRouterResync

      // Clean the address bar synchronously before navigating. The auth-null
      // redirect can render before a router navigation flushes, and
      // `RequireAuth` builds `returnTo` from `effectiveLocation`, which
      // prefers the live URL. This must not depend on the live pathname
      // matching the router: MemoryRouter tests leave `window.location` on a
      // different path, and gating the write on that match left the stale URL
      // in place for the redirect to pick up. In production this is the same
      // clean; when there is no window there is nothing to synchronize.
      if (needsCleanup && typeof window !== 'undefined') {
        window.history.replaceState(window.history.state, '', nextLocation)
      }

      if (needsCleanup) {
        navigate(nextLocation, { replace: true })
      }
    },
    [navigate, queryClient],
  )

  useEffect(() => {
    const handleUnauthorized = () => {
      // An initial 401 is an anonymous visit, not an expired session: keeping
      // the deep link in `returnTo` lets the user land on it after login. A
      // 401 while a user was signed in is a real session end and must not
      // resurrect that user's selection or camera.
      const hadUser = Boolean(
        queryClient.getQueryData<MeResponse | null>(ME_QUERY_KEY)?.user,
      )

      resetSessionCache(hadUser)
    }

    window.addEventListener(UNAUTHORIZED_EVENT, handleUnauthorized)

    return () => {
      window.removeEventListener(UNAUTHORIZED_EVENT, handleUnauthorized)
    }
  }, [queryClient, resetSessionCache])

  const login = useCallback(
    async (username: string, password: string) => {
      await apiFetch<LoginResponse>('/api/v1/auth/login', {
        method: 'POST',
        body: { username, password },
      })
      await queryClient.invalidateQueries({ queryKey: ME_QUERY_KEY })
    },
    [queryClient],
  )

  const logout = useCallback(async () => {
    try {
      await apiFetch<void>('/api/v1/auth/logout', { method: 'POST' })
    } catch {
      // An expired session still logs the user out locally.
    } finally {
      resetSessionCache()
    }
  }, [resetSessionCache])

  const refetchMe = meQuery.refetch

  const refetch = useCallback(async () => {
    await refetchMe()
  }, [refetchMe])

  const isError = meQuery.isError && !isUnauthorizedError(meQuery.error)

  const value = useMemo<AuthContextValue>(
    () => ({
      user: meQuery.data?.user ?? null,
      isLoading: meQuery.isPending,
      isError,
      refetch,
      login,
      logout,
    }),
    [
      isError,
      login,
      logout,
      meQuery.data?.user,
      meQuery.isPending,
      refetch,
    ],
  )

  return <AuthContext.Provider value={value}>{children}</AuthContext.Provider>
}
