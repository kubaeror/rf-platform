import { createContext, useCallback, useEffect, useMemo, useRef, useState } from 'react'
import type { ReactNode } from 'react'
import { useQuery, useQueryClient } from '@tanstack/react-query'
import { useLocation, useNavigate } from 'react-router-dom'

import { ApiError, apiFetch, UNAUTHORIZED_EVENT } from '@/lib/api'
import { stripMapSessionParams } from '@/features/map/mapSearch'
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
  /** True after an authenticated session ended and map params were cleared. */
  sessionEnded?: boolean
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
  const [sessionEnded, setSessionEnded] = useState(false)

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
      useUiStore.getState().resetUiState()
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
      sessionEnded,
    }),
    [
      isError,
      login,
      logout,
      meQuery.data?.user,
      meQuery.isPending,
      refetch,
      sessionEnded,
    ],
  )

  return <AuthContext.Provider value={value}>{children}</AuthContext.Provider>
}
