import { createContext, useContext } from 'react'

import type { PublicConfigResponse } from '@/types/api'

/** TanStack Query key for the public runtime configuration. */
export const APP_CONFIG_QUERY_KEY = ['config'] as const

/** The public config refreshes on this cadence and on window focus. */
export const APP_CONFIG_REFETCH_INTERVAL_MS = 30_000

/**
 * Fail-open defaults rendered before the first response, on error, or in
 * component tests that do not mount ConfigProvider. Mirrors the backend's
 * disabled fallback snapshot.
 */
export const DEFAULT_APP_CONFIG: PublicConfigResponse = {
  maintenance_mode: false,
  read_only_mode: false,
  features: { experimental_map_layers: false },
  version: null,
}

export interface AppConfigContextValue {
  config: PublicConfigResponse
  isLoading: boolean
  isError: boolean
  refetch: () => Promise<void>
}

const fallbackContext: AppConfigContextValue = {
  config: DEFAULT_APP_CONFIG,
  isLoading: false,
  isError: false,
  refetch: async () => {},
}

export const AppConfigContext =
  createContext<AppConfigContextValue>(fallbackContext)

/** Read the public runtime configuration provided by ConfigProvider. */
export function useAppConfig(): AppConfigContextValue {
  return useContext(AppConfigContext)
}
