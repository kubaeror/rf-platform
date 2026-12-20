import { useQuery } from '@tanstack/react-query'
import { useCallback, useMemo, type ReactNode } from 'react'

import { apiFetch } from '@/lib/api'
import type { PublicConfigResponse } from '@/types/api'

import {
  APP_CONFIG_QUERY_KEY,
  APP_CONFIG_REFETCH_INTERVAL_MS,
  AppConfigContext,
  DEFAULT_APP_CONFIG,
  type AppConfigContextValue,
} from './useAppConfig'

/**
 * Public configuration provider mounted in RootLayout outside AuthProvider so
 * `/login` and the maintenance screen receive flags too. Children render
 * immediately with fail-open defaults; public GET requests refresh every 30 s
 * and on window focus. Fetch errors keep the disabled defaults and never block
 * the public page.
 */
export function ConfigProvider({ children }: { children: ReactNode }) {
  const {
    data,
    isPending,
    isError,
    refetch: refetchQuery,
  } = useQuery<PublicConfigResponse>({
    queryKey: APP_CONFIG_QUERY_KEY,
    queryFn: ({ signal }) =>
      apiFetch<PublicConfigResponse>('/api/v1/config', {
        signal,
        cache: false,
      }),
    refetchInterval: APP_CONFIG_REFETCH_INTERVAL_MS,
    refetchOnWindowFocus: true,
    staleTime: 0,
  })

  const refetch = useCallback(async () => {
    await refetchQuery()
  }, [refetchQuery])

  const value = useMemo<AppConfigContextValue>(
    () => ({
      config: data ?? DEFAULT_APP_CONFIG,
      isLoading: isPending,
      isError,
      refetch,
    }),
    [data, isError, isPending, refetch],
  )

  return (
    <AppConfigContext.Provider value={value}>
      {children}
    </AppConfigContext.Provider>
  )
}
