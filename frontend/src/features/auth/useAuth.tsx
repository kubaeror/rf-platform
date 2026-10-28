import { useContext } from 'react'

import { AuthContext, type AuthContextValue } from './AuthProvider'

export type { AuthUser } from '@/types/api'

export function useAuth(): AuthContextValue {
  const context = useContext(AuthContext)

  if (!context) {
    throw new Error('useAuth must be used within an AuthProvider')
  }

  return context
}
