import { useMemo } from 'react'
import { RouterProvider, type RouterProviderProps } from 'react-router-dom'

import { createAppRouter } from '@/app/router'

export interface AppProps {
  router?: RouterProviderProps['router']
}

let browserRouter: RouterProviderProps['router'] | null = null

function getBrowserRouter(): RouterProviderProps['router'] {
  browserRouter ??= createAppRouter()
  return browserRouter
}

function App({ router }: AppProps = {}) {
  const activeRouter = useMemo(() => router ?? getBrowserRouter(), [router])

  return <RouterProvider router={activeRouter} />
}

export default App
