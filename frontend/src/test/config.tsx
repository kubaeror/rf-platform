import type { ReactNode } from 'react'

import {
  AppConfigContext,
  DEFAULT_APP_CONFIG,
  type AppConfigContextValue,
} from '@/features/config/useAppConfig'
import type { PublicConfigResponse } from '@/types/api'

export interface ConfigTestProviderProps {
  children: ReactNode
  maintenanceMode?: boolean
  readOnlyMode?: boolean
  experimentalMapLayers?: boolean
  version?: string | null
  isLoading?: boolean
  isError?: boolean
  onRefetch?: () => Promise<void> | void
  config?: Partial<PublicConfigResponse>
}

/**
 * Test wrapper that injects a static public config without hitting the network.
 * Defaults are the fail-open disabled values; tests explicitly enable flags.
 */
export function ConfigTestProvider({
  children,
  maintenanceMode = false,
  readOnlyMode = false,
  experimentalMapLayers = false,
  version = null,
  isLoading = false,
  isError = false,
  onRefetch,
  config,
}: ConfigTestProviderProps) {
  const resolved: PublicConfigResponse = {
    ...DEFAULT_APP_CONFIG,
    maintenance_mode: maintenanceMode,
    read_only_mode: readOnlyMode,
    features: {
      ...DEFAULT_APP_CONFIG.features,
      experimental_map_layers: experimentalMapLayers,
    },
    version,
    ...config,
    ...(config?.features ? { features: { ...DEFAULT_APP_CONFIG.features, ...config.features } } : {}),
  }
  const value: AppConfigContextValue = {
    config: resolved,
    isLoading,
    isError,
    refetch: async () => {
      await onRefetch?.()
    },
  }
  return (
    <AppConfigContext.Provider value={value}>
      {children}
    </AppConfigContext.Provider>
  )
}
