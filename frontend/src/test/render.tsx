import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { render, type RenderOptions } from '@testing-library/react'
import { http, HttpResponse } from 'msw'
import {
  cloneElement,
  useEffect,
  type ReactElement,
  type ReactNode,
} from 'react'
import {
  createMemoryRouter,
  MemoryRouter,
  type RouterProviderProps,
} from 'react-router-dom'

import App, { type AppProps } from '@/App'
import { RootErrorBoundary } from '@/app/RootErrorBoundary'
import { appRoutes } from '@/app/router'
import { TooltipProvider } from '@/components/ui/tooltip'
import { AuthProvider } from '@/features/auth/AuthProvider'
import {
  MapUiProvider,
  useMapUi,
  type MapUiContextValue,
  type MapUiInitialState,
} from '@/features/map/MapUiProvider'
import { ThemeProvider } from '@/theme/ThemeProvider'
import type { AuthUser } from '@/types/api'
import { server } from './msw'

export interface RenderWithProvidersOptions extends Omit<RenderOptions, 'wrapper'> {
  route?: string
  /** Initial state for the map-scoped provider in component tests. */
  mapUi?: MapUiInitialState
}

let testMapUi: MapUiContextValue | null = null
let pendingMapUiInitial: MapUiInitialState | undefined

function MapUiTestProbe() {
  const ui = useMapUi()
  useEffect(() => {
    testMapUi = ui
  }, [ui])
  return null
}

/** Seed the map provider state for the next `renderWithProviders` mount. */
export function seedRenderedMapUi(initial?: MapUiInitialState) {
  pendingMapUiInitial = initial
}

/** Reset the map UI test capture between test cases. */
export function resetRenderedMapUi() {
  testMapUi = null
  pendingMapUiInitial = undefined
}

/** Read the latest map provider state from a rendered component test. */
export function getRenderedMapUi(): MapUiContextValue {
  if (!testMapUi) {
    throw new Error('No MapUiProvider is mounted in this render')
  }
  return testMapUi
}

/** Provider wrapper for tests that render components outside renderWithProviders. */
export function MapUiTestProvider({
  children,
  initialState,
}: {
  children: ReactNode
  initialState?: MapUiInitialState
}) {
  return (
    <MapUiProvider initialState={initialState ?? pendingMapUiInitial}>
      <MapUiTestProbe />
      {children}
    </MapUiProvider>
  )
}

export interface RenderAppOptions extends RenderWithProvidersOptions {
  user?: AuthUser | null
}

type AppRouter = RouterProviderProps['router']

function createTestQueryClient() {
  return new QueryClient({
    defaultOptions: {
      queries: { retry: false },
      mutations: { retry: false },
    },
  })
}

function isAppElement(ui: ReactElement): ui is ReactElement<AppProps> {
  return ui.type === App
}

export function renderWithProviders(
  ui: ReactElement,
  { route = '/', mapUi, ...options }: RenderWithProvidersOptions = {},
) {
  const queryClient = createTestQueryClient()
  let router: AppRouter | undefined
  let element = ui
  testMapUi = null

  if (isAppElement(ui)) {
    router = createMemoryRouter(appRoutes, { initialEntries: [route] })
    element = cloneElement(ui, { router })
  }

  const rendersRouteTree = router !== undefined
  const mapUiInitial = rendersRouteTree
    ? undefined
    : (mapUi ?? pendingMapUiInitial)
  if (!rendersRouteTree) {
    pendingMapUiInitial = undefined
  }

  function Wrapper({ children }: { children: ReactNode }) {
    if (rendersRouteTree) {
      return (
        <RootErrorBoundary>
          <QueryClientProvider client={queryClient}>
            <ThemeProvider>
              <TooltipProvider>{children}</TooltipProvider>
            </ThemeProvider>
          </QueryClientProvider>
        </RootErrorBoundary>
      )
    }

    return (
      <RootErrorBoundary>
        <QueryClientProvider client={queryClient}>
          <ThemeProvider>
            <TooltipProvider>
              <MemoryRouter initialEntries={[route]}>
                <AuthProvider>
                  <MapUiProvider initialState={mapUiInitial}>
                    <MapUiTestProbe />
                    {children}
                  </MapUiProvider>
                </AuthProvider>
              </MemoryRouter>
            </TooltipProvider>
          </ThemeProvider>
        </QueryClientProvider>
      </RootErrorBoundary>
    )
  }

  return {
    queryClient,
    router,
    ...render(element, { wrapper: Wrapper, ...options }),
  }
}

export function renderApp({
  route = '/',
  user,
  ...options
}: RenderAppOptions = {}) {
  if (user !== undefined) {
    server.use(
      http.get('/api/v1/auth/me', () => {
        if (user === null) {
          return HttpResponse.json(
            {
              error: {
                code: 'unauthorized',
                message: 'authentication required',
              },
            },
            { status: 401 },
          )
        }

        return HttpResponse.json({ user })
      }),
    )
  }

  const result = renderWithProviders(<App />, { route, ...options })
  const router = result.router

  if (!router) {
    throw new Error('renderApp did not create an application router')
  }

  return { ...result, router }
}
