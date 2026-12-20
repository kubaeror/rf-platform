import { screen } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { http, HttpResponse } from 'msw'
import { afterEach, describe, expect, it } from 'vitest'

import { ME_QUERY_KEY } from '@/features/auth/AuthProvider'
import { useAuth } from '@/features/auth/useAuth'
import { server } from '@/test/msw'
import { renderWithProviders } from '@/test/render'

const originalServiceWorker = Object.getOwnPropertyDescriptor(
  navigator,
  'serviceWorker',
)

function restoreServiceWorker() {
  if (originalServiceWorker) {
    Object.defineProperty(navigator, 'serviceWorker', originalServiceWorker)
  } else {
    Reflect.deleteProperty(navigator, 'serviceWorker')
  }
}

function AuthProbe() {
  const { user, logout } = useAuth()

  return (
    <div>
      <span>{user?.username ?? 'anonymous'}</span>
      <button type="button" onClick={() => void logout()}>
        Test logout
      </button>
    </div>
  )
}

afterEach(() => {
  restoreServiceWorker()
})

describe('AuthProvider push cleanup with a pending service worker', () => {
  it('does not hang logout when navigator.serviceWorker.ready never settles', async () => {
    Object.defineProperty(navigator, 'serviceWorker', {
      configurable: true,
      writable: true,
      value: {
        // Deliberately no getRegistration: the helper must race `ready` with
        // its timeout instead of awaiting this promise forever.
        ready: new Promise(() => {}),
      },
    })
    let logoutCalls = 0
    server.use(
      http.post('/api/v1/auth/logout', () => {
        logoutCalls += 1
        return new HttpResponse(null, { status: 204 })
      }),
    )

    const { queryClient } = renderWithProviders(<AuthProbe />)
    expect(await screen.findByText('tester')).toBeInTheDocument()
    queryClient.setQueryData(['me', 'favorites', 'all'], { items: ['old'] })

    const user = userEvent.setup()
    await user.click(screen.getByRole('button', { name: 'Test logout' }))

    expect(await screen.findByText('anonymous')).toBeInTheDocument()
    expect(logoutCalls).toBe(1)
    expect(queryClient.getQueryData(ME_QUERY_KEY)).toBeNull()
    expect(
      queryClient.getQueryData(['me', 'favorites', 'all']),
    ).toBeUndefined()
  })
})
