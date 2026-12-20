import {
  createContext,
  useCallback,
  useContext,
  useMemo,
  type ReactNode,
} from 'react'

import { useAuth } from '@/features/auth/useAuth'
import type {
  UpdateUserPreferencesInput,
  UserPreferences,
} from '@/types/api'

import { usePreferences, useUpdatePreferences } from './usePreferences'

/**
 * Fallback values rendered before preferences load, on error, or for public
 * pages. They mirror the backend defaults without writing anything.
 */
export const DEFAULT_USER_PREFERENCES: UserPreferences = {
  toast_enabled: true,
  sound_enabled: false,
  default_map_query: null,
  frequency_unit: 'auto',
  distance_unit: 'km',
  updated_at: '1970-01-01T00:00:00.000Z',
}

export interface PreferencesContextValue {
  preferences: UserPreferences
  isLoading: boolean
  isError: boolean
  refetch: () => Promise<void>
  updatePreferences: (
    input: UpdateUserPreferencesInput,
  ) => Promise<UserPreferences>
}

const fallbackContext: PreferencesContextValue = {
  preferences: DEFAULT_USER_PREFERENCES,
  isLoading: false,
  isError: false,
  refetch: async () => {},
  updatePreferences: async () => {
    throw new Error('Preferences are unavailable.')
  },
}

export const PreferencesContext =
  createContext<PreferencesContextValue>(fallbackContext)

/**
 * Session-scoped preferences provider. Children render immediately with
 * fallback defaults; the protected query is only enabled once a session user
 * exists, so /login and anonymous visits never issue a preferences request.
 */
export function PreferencesProvider({ children }: { children: ReactNode }) {
  const { user, isLoading: authLoading } = useAuth()
  const enabled = user !== null
  const {
    data,
    isPending,
    isError: queryIsError,
    refetch: refetchQuery,
  } = usePreferences(enabled)
  const { mutateAsync } = useUpdatePreferences()

  const refetch = useCallback(async () => {
    if (!enabled) {
      return
    }
    await refetchQuery()
  }, [enabled, refetchQuery])

  const updatePreferences = useCallback(
    (input: UpdateUserPreferencesInput) => mutateAsync(input),
    [mutateAsync],
  )

  const value = useMemo<PreferencesContextValue>(
    () => ({
      preferences:
        enabled && data !== undefined ? data : DEFAULT_USER_PREFERENCES,
      isLoading: authLoading || (enabled && isPending),
      isError: enabled && queryIsError,
      refetch,
      updatePreferences,
    }),
    [
      authLoading,
      data,
      enabled,
      isPending,
      queryIsError,
      refetch,
      updatePreferences,
    ],
  )

  return (
    <PreferencesContext.Provider value={value}>
      {children}
    </PreferencesContext.Provider>
  )
}

export function usePreferencesContext(): PreferencesContextValue {
  return useContext(PreferencesContext)
}
