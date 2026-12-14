import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { render } from '@testing-library/react'
import { http, HttpResponse } from 'msw'
import { createMemoryRouter, Outlet, RouterProvider, type RouteObject } from 'react-router-dom'

import { RootErrorBoundary } from '@/app/RootErrorBoundary'
import { TooltipProvider } from '@/components/ui/tooltip'
import { AuthProvider } from '@/features/auth/AuthProvider'
import { server } from '@/test/msw'
import { ThemeProvider } from '@/theme/ThemeProvider'
import type { AuthUser, Role } from '@/types/api'

export const ADMIN_USER: AuthUser = {
  id: 'admin-1',
  username: 'anna',
  role: 'admin',
}

export const REGULAR_USER: AuthUser = {
  id: 'user-1',
  username: 'anna',
  role: 'user',
}

export function mockMe(roleOrUser: Role | AuthUser): AuthUser {
  const user: AuthUser =
    typeof roleOrUser === 'string'
      ? {
          id: roleOrUser === 'admin' ? 'admin-1' : 'user-1',
          username: 'anna',
          role: roleOrUser,
        }
      : roleOrUser

  server.use(
    http.get('/api/v1/auth/me', () => HttpResponse.json({ user })),
  )

  return user
}

export interface RenderWithDataRouterOptions {
  initialEntries?: string[]
  user?: AuthUser
}

export function renderWithDataRouter(
  routes: RouteObject[],
  { initialEntries = ['/'], user = ADMIN_USER }: RenderWithDataRouterOptions = {},
) {
  mockMe(user)

  const queryClient = new QueryClient({
    defaultOptions: {
      queries: { retry: false },
      mutations: { retry: false },
    },
  })

  const router = createMemoryRouter(
    [
      {
        element: (
          <AuthProvider>
            <Outlet />
          </AuthProvider>
        ),
        children: routes,
      },
    ],
    { initialEntries },
  )

  const result = render(
    <RootErrorBoundary>
      <QueryClientProvider client={queryClient}>
        <ThemeProvider>
          <TooltipProvider>
            <RouterProvider router={router} />
          </TooltipProvider>
        </ThemeProvider>
      </QueryClientProvider>
    </RootErrorBoundary>,
  )

  return { ...result, router, queryClient }
}
