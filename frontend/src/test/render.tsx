import { QueryClient } from '@tanstack/react-query'
import { render, type RenderOptions } from '@testing-library/react'
import { http, HttpResponse } from 'msw'
import {
  cloneElement,
  isValidElement,
  useEffect,
  useState,
  type ReactElement,
  type ReactNode,
} from 'react'
import {
  createMemoryRouter,
  MemoryRouter,
  type RouterProviderProps,
} from 'react-router-dom'

import App, { type AppProps } from '@/App'
import { AppProviders } from '@/app/AppProviders'
import { RootErrorBoundary } from '@/app/RootErrorBoundary'
import { appRoutes } from '@/app/router'
import { AuthProvider } from '@/features/auth/AuthProvider'
import {
  MapUiProvider,
  useMapUi,
  type MapUiContextValue,
  type MapUiInitialState,
} from '@/features/map/MapUiProvider'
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

    return () => {
      if (testMapUi === ui) {
        testMapUi = null
      }
    }
  }, [ui])
  return null
}

/**
 * A MapPage (or a fragment containing one) mounts its own MapUiProvider.
 * Wrapping it in another provider would leave `getRenderedMapUi()` reading
 * the unused outer provider, so detect it without importing the route.
 */
function elementOwnsMapUiProvider(node: ReactNode): boolean {
  if (Array.isArray(node)) {
    return node.some(elementOwnsMapUiProvider)
  }

  if (!isValidElement(node)) {
    return false
  }

  const type = node.type as { ownsMapUiProvider?: boolean }
  if (type?.ownsMapUiProvider === true) {
    return true
  }

  const props = node.props as { children?: ReactNode }
  return elementOwnsMapUiProvider(props.children)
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
  const [initial] = useState<MapUiInitialState | undefined>(
    () => initialState ?? pendingMapUiInitial,
  )

  useEffect(() => {
    pendingMapUiInitial = undefined
  }, [])

  return (
    <MapUiProvider initialState={initial}>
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
  const ownsMapUiProvider = elementOwnsMapUiProvider(element)
  const requestedMapUi = mapUi ?? pendingMapUiInitial
  pendingMapUiInitial = undefined
  if (
    requestedMapUi &&
    isValidElement(element) &&
    (element.type as { ownsMapUiProvider?: boolean }).ownsMapUiProvider ===
      true
  ) {
    element = cloneElement(
      element as ReactElement<{ initialState?: MapUiInitialState }>,
      { initialState: requestedMapUi },
    )
  }
  const mapUiInitial =
    rendersRouteTree || ownsMapUiProvider ? undefined : requestedMapUi

  function Wrapper({ children }: { children: ReactNode }) {
    if (rendersRouteTree) {
      return (
        <RootErrorBoundary>
          <AppProviders queryClient={queryClient}>{children}</AppProviders>
        </RootErrorBoundary>
      )
    }

    return (
      <RootErrorBoundary>
        <AppProviders queryClient={queryClient}>
          <MemoryRouter initialEntries={[route]}>
            <AuthProvider>
              {ownsMapUiProvider ? (
                children
              ) : (
                <MapUiProvider initialState={mapUiInitial}>
                  <MapUiTestProbe />
                  {children}
                </MapUiProvider>
              )}
            </AuthProvider>
          </MemoryRouter>
        </AppProviders>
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
