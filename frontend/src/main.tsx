import { StrictMode } from 'react'
import { createRoot } from 'react-dom/client'
import { Toaster } from 'sonner'

import './index.css'
import App from './App.tsx'
import { AppProviders } from '@/app/AppProviders'
import { RootErrorBoundary } from '@/app/RootErrorBoundary'
import { createAppRouter } from '@/app/router'
import {
  handlePushNavigationMessages,
  handlePushSubscriptionChange,
} from '@/features/push/push'
import { registerServiceWorker } from '@/pwa/register'
import { useTheme } from '@/theme/ThemeProvider'

function RootToaster() {
  const { theme } = useTheme()

  return <Toaster theme={theme} position="bottom-right" richColors />
}

registerServiceWorker()
handlePushSubscriptionChange()
handlePushNavigationMessages()

const router = createAppRouter()

createRoot(document.getElementById('root')!).render(
  <StrictMode>
    <RootErrorBoundary>
      <AppProviders>
        <App router={router} />
        <RootToaster />
      </AppProviders>
    </RootErrorBoundary>
  </StrictMode>,
)
