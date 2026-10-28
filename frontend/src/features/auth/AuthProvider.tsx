import { createContext, useCallback, useEffect, useMemo } from 'react'
import type { ReactNode } from 'react'
import { useQuery, useQueryClient } from '@tanstack/react-query'

import { apiFetch, UNAUTHORIZED_EVENT } from '@/lib/api'
import type { AuthUser, LoginResponse, MeResponse } from '@/types/api'

export const ME_QUERY_KEY = ['me'] as const

export interface AuthContextValue {
  user: AuthUser | null
  isLoading: boolean
  login: (username: string, password: string) => Promise<void>
  logout: () => Promise<void>
}

export const AuthContext = createContext<AuthContextValue | null>(null)

export function AuthProvider({ children }: { children: ReactNode }) {
  const queryClient = useQueryClient()

  const meQuery = useQuery<MeResponse | null>({
    queryKey: ME_QUERY_KEY,
    queryFn: () => apiFetch<MeResponse>('/api/v1/auth/me'),
    retry: false,
  })

  useEffect(() => {
    const handleUnauthorized = () => {
      queryClient.setQueryData(ME_QUERY_KEY, null)
    }

    window.addEventListener(UNAUTHORIZED_EVENT, handleUnauthorized)

    return () => {
      window.removeEventListener(UNAUTHORIZED_EVENT, handleUnauthorized)
    }
  }, [queryClient])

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
      queryClient.setQueryData(ME_QUERY_KEY, null)
    }
  }, [queryClient])

  const value = useMemo<AuthContextValue>(
    () => ({
      user: meQuery.data?.user ?? null,
      isLoading: meQuery.isPending,
      login,
      logout,
    }),
    [login, logout, meQuery.data?.user, meQuery.isPending],
  )

  return <AuthContext.Provider value={value}>{children}</AuthContext.Provider>
}
