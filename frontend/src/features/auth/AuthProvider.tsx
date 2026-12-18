import { createContext, useCallback, useEffect, useMemo, useRef, useState } from 'react'
import type { ReactNode } from 'react'
import { useQuery, useQueryClient } from '@tanstack/react-query'
import { useLocation, useNavigate } from 'react-router-dom'

import { ApiError, apiFetch, UNAUTHORIZED_EVENT } from '@/lib/api'
import { APP_CONFIG_QUERY_KEY } from '@/features/config/useAppConfig'
import { unsubscribeFromPush } from '@/features/push/push'
import { stripMapSessionParams } from '@/features/map/mapSearch'
import type { AuthUser, LoginResponse, MeResponse } from '@/types/api'

export const ME_QUERY_KEY = ['me'] as const

export interface AuthContextValue {
  user: AuthUser | null
  isLoading: boolean
  isError: boolean
  /** True while the session query (including a retry) is in flight. */
  isFetching: boolean
  refetch: () => Promise<void>
  login: (username: string, password: string) => Promise<void>
  logout: () => Promise<void>
  /** True after an authenticated session ended and map params were cleared. */
  sessionEnded?: boolean
}

function isUnauthorizedError(error: unknown): boolean {
  return error instanceof ApiError && error.status === 401
}

/**
 * Clear the app-level offline API cache without pulling IndexedDB code into the
 * entry bundle. Failures are best-effort and never block session cleanup.
 */
async function clearOfflineCacheBestEffort(): Promise<void> {
  try {
    const { clearOfflineCache } = await import('@/lib/offlineCache')
    await clearOfflineCache()
  } catch {
    // Best effort; session cleanup must still proceed.
  }
}

export const AuthContext = createContext<AuthContextValue | null>(null)

export function AuthProvider({ children }: { children: ReactNode }) {
  const queryClient = useQueryClient()
  const location = useLocation()
  const navigate = useNavigate()
  // Keep the latest router location without making the stable cleanup callback
  // depend on it (and without reading a stale closure from a logout handler).
  const locationRef = useRef(location)
  const [sessionEnded, setSessionEnded] = useState(false)

  useEffect(() => {
    locationRef.current = location
  }, [location])

  const meQuery = useQuery<MeResponse | null>({
    queryKey: ME_QUERY_KEY,
    queryFn: () => apiFetch<MeResponse>('/api/v1/auth/me'),
    retry: false,
  })

  // TanStack Query clears `error` and flips status back to pending while a
  // failed query refetches. Track an explicit retry so the auth error UI (and
  // its pending retry state) stays mounted instead of flashing the skeleton.
  const [isRetrying, setIsRetrying] = useState(false)

  /**
   * Drop every cached payload from the previous session while keeping only the
   * root `me` auth query itself so auth state can settle to "logged out"
   * without a refetch. Personal `['me', ...]` subtrees (map views, favorites,
   * preferences) are cleared too because they belong to the previous user.
   * Without this, a new login could briefly paint the old user's stations,
   * scans, saved views, favorites, or admin rows. Map UI state is scoped to
   * the `/map` provider mount and therefore disappears when logout redirects
   * away from the map; the router URL cleanup below removes any durable
   * session params.
   */
  const resetSessionCache = useCallback(
    (clearDeepLink = true) => {
      // Public runtime config is not personal data: keep it (and its in-flight
      // request) so logout/401 during maintenance still has flags for the
      // maintenance screen and banners.
      const isSessionQuery = (query: { queryKey: readonly unknown[] }) =>
        query.queryKey[0] !== ME_QUERY_KEY[0] &&
        query.queryKey[0] !== APP_CONFIG_QUERY_KEY[0]
      void queryClient.cancelQueries({ predicate: isSessionQuery })
      queryClient.removeQueries({
        predicate: (query) =>
          isSessionQuery(query) || query.queryKey.length > 1,
      })
      if (clearDeepLink) {
        setSessionEnded(true)
      }
      queryClient.setQueryData(ME_QUERY_KEY, null)

      if (!clearDeepLink) {
        return
      }

      // Drop the previous session's selection and camera from the router URL
      // as well, otherwise the login redirect's `returnTo` would reopen them.
      // `as_of` is a shared time preference and is left untouched. React Router
      // is the single URL owner, so a replace navigation is the only cleanup
      // needed; no direct window.history writes or live-URL shadowing.
      const routerLocation = locationRef.current
      const nextSearch = stripMapSessionParams(routerLocation.search)
      const nextLocation = `${routerLocation.pathname}${
        nextSearch ? `?${nextSearch}` : ''
      }${routerLocation.hash}`

      if (nextSearch !== routerLocation.search.replace(/^\?/, '')) {
        navigate(nextLocation, { replace: true })
      }
    },
    [navigate, queryClient],
  )

  useEffect(() => {
    const handleUnauthorized = () => {
      // Invalidate the browser push endpoint locally; the server removes the
      // stale registration after a 410 from the push service. Never delete the
      // server row here because the session is already gone (no CSRF/session).
      try {
        void Promise.resolve(
          unsubscribeFromPush({ deleteServer: false }),
        ).catch(() => {})
      } catch {
        // Best effort; session cleanup must still proceed.
      }
      void clearOfflineCacheBestEffort()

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
      setSessionEnded(false)
      await queryClient.invalidateQueries({ queryKey: ME_QUERY_KEY })
    },
    [queryClient],
  )

  const logout = useCallback(async () => {
    // Remove the browser subscription and its server row while the session and
    // CSRF token are still valid. Cleanup failure must never block logout.
    try {
      await Promise.resolve(
        unsubscribeFromPush({ deleteServer: true }),
      ).catch(() => {})
    } catch {
      // Best effort; continue with the logout request.
    }

    try {
      await apiFetch<void>('/api/v1/auth/logout', { method: 'POST' })
    } catch {
      // An expired session still logs the user out locally.
    } finally {
      resetSessionCache()
      void clearOfflineCacheBestEffort()
    }
  }, [resetSessionCache])

  const refetchMe = meQuery.refetch

  const refetch = useCallback(async () => {
    if (meQuery.isError && !isUnauthorizedError(meQuery.error)) {
      setIsRetrying(true)
    }

    try {
      await refetchMe()
    } finally {
      setIsRetrying(false)
    }
  }, [meQuery.error, meQuery.isError, refetchMe])

  const unauthorized =
    meQuery.isError && isUnauthorizedError(meQuery.error)
  const isError =
    !unauthorized && (meQuery.isError || isRetrying)
  // While retrying a failed session check keep the error screen visible
  // instead of flashing the initial loading skeleton.
  const isLoading = meQuery.isPending && !isError

  const value = useMemo<AuthContextValue>(
    () => ({
      user: meQuery.data?.user ?? null,
      isLoading,
      isError,
      isFetching: meQuery.isFetching || isRetrying,
      refetch,
      login,
      logout,
      sessionEnded,
    }),
    [
      isError,
      isLoading,
      isRetrying,
      login,
      logout,
      meQuery.data?.user,
      meQuery.isFetching,
      refetch,
      sessionEnded,
    ],
  )

  return <AuthContext.Provider value={value}>{children}</AuthContext.Provider>
}
