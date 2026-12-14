import { StrictMode } from 'react'
import { createRoot } from 'react-dom/client'
import { QueryClientProvider } from '@tanstack/react-query'
import { Toaster } from 'sonner'

import './index.css'
import App from './App.tsx'
import { RootErrorBoundary } from '@/app/RootErrorBoundary'
import { createAppRouter } from '@/app/router'
import { TooltipProvider } from '@/components/ui/tooltip'
import { queryClient } from '@/lib/queryClient'
import { ThemeProvider, useTheme } from '@/theme/ThemeProvider'

function RootToaster() {
  const { theme } = useTheme()

  return <Toaster theme={theme} position="bottom-right" richColors />
}

const router = createAppRouter()

createRoot(document.getElementById('root')!).render(
  <StrictMode>
    <RootErrorBoundary>
      <QueryClientProvider client={queryClient}>
        <ThemeProvider>
          <TooltipProvider>
            <App router={router} />
            <RootToaster />
          </TooltipProvider>
        </ThemeProvider>
      </QueryClientProvider>
    </RootErrorBoundary>
  </StrictMode>,
)
