import { QueryClientProvider, type QueryClient } from '@tanstack/react-query'
import type { ReactNode } from 'react'

import { TooltipProvider } from '@/components/ui/tooltip'
import { queryClient as defaultQueryClient } from '@/lib/queryClient'
import { ThemeProvider } from '@/theme/ThemeProvider'

export interface AppProvidersProps {
  children: ReactNode
  queryClient?: QueryClient
}

/**
 * Single provider stack shared by the app entrypoint and tests. The root error
 * boundary lives outside this stack so provider and render failures are caught
 * once by the application root.
 */
export function AppProviders({
  children,
  queryClient = defaultQueryClient,
}: AppProvidersProps) {
  return (
    <QueryClientProvider client={queryClient}>
      <ThemeProvider>
        <TooltipProvider>{children}</TooltipProvider>
      </ThemeProvider>
    </QueryClientProvider>
  )
}
