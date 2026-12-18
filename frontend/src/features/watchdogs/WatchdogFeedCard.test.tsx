import { screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { http, HttpResponse } from 'msw'
import { toast } from 'sonner'
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest'

import { WatchdogFeedCard } from '@/features/watchdogs/WatchdogFeedCard'
import { server } from '@/test/msw'
import { renderWithProviders } from '@/test/render'
import type { WatchdogFeedTokenStatus } from '@/types/api'

vi.mock('sonner', () => ({
  toast: {
    success: vi.fn(),
    error: vi.fn(),
  },
}))

const TEST_TOKEN = `rfwf_${'A'.repeat(43)}`
const ROTATED_TOKEN = `rfwf_${'B'.repeat(43)}`
const FEED_PATH = `/api/v1/feeds/watchdogs/${TEST_TOKEN}.atom`
const ROTATED_FEED_PATH = `/api/v1/feeds/watchdogs/${ROTATED_TOKEN}.atom`
const CREATED_AT = '2026-12-10T10:00:00Z'
const LAST_USED_AT = '2026-12-12T11:30:00Z'

const DISABLED: WatchdogFeedTokenStatus = {
  enabled: false,
  created_at: null,
  last_used_at: null,
}

const ENABLED: WatchdogFeedTokenStatus = {
  enabled: true,
  created_at: CREATED_AT,
  last_used_at: LAST_USED_AT,
}

const originalClipboard = Object.getOwnPropertyDescriptor(
  navigator,
  'clipboard',
)

function installClipboard(writeText: () => Promise<void>) {
  Object.defineProperty(navigator, 'clipboard', {
    configurable: true,
    value: { writeText },
  })
}

function restoreClipboard() {
  if (originalClipboard) {
    Object.defineProperty(navigator, 'clipboard', originalClipboard)
  } else {
    Reflect.deleteProperty(navigator, 'clipboard')
  }
}

function statusHandler(status: WatchdogFeedTokenStatus) {
  return http.get('/api/v1/watchdogs/feed-token', () =>
    HttpResponse.json(status),
  )
}

function createdHandler(
  token = TEST_TOKEN,
  feedPath = FEED_PATH,
  createdAt = CREATED_AT,
) {
  return http.post('/api/v1/watchdogs/feed-token', () =>
    HttpResponse.json(
      { token, feed_path: feedPath, created_at: createdAt },
      { status: 201 },
    ),
  )
}

function renderCard() {
  return renderWithProviders(<WatchdogFeedCard />)
}

beforeAll(() => {
  Element.prototype.hasPointerCapture = () => false
  Element.prototype.setPointerCapture = () => {}
  Element.prototype.releasePointerCapture = () => {}
  Element.prototype.scrollIntoView = () => {}
})

beforeEach(() => {
  vi.clearAllMocks()
})

afterEach(() => {
  restoreClipboard()
  vi.unstubAllGlobals()
  vi.restoreAllMocks()
})

describe('WatchdogFeedCard', () => {
  it('shows a loading indicator while the status request is pending', async () => {
    server.use(
      http.get('/api/v1/watchdogs/feed-token', async () => {
        await new Promise((resolve) => setTimeout(resolve, 50))
        return HttpResponse.json(DISABLED)
      }),
    )

    renderCard()

    expect(
      screen.getByRole('status', { name: 'Ładowanie…' }),
    ).toBeInTheDocument()
    expect(
      await screen.findByRole('button', { name: 'Wygeneruj adres Atom' }),
    ).toBeEnabled()
  })

  it('shows the disabled state with the generate action and accessible heading', async () => {
    server.use(statusHandler(DISABLED))

    renderCard()

    expect(
      await screen.findByRole('heading', {
        level: 2,
        name: 'Kanał Atom (RSS/Atom)',
      }),
    ).toBeInTheDocument()
    expect(
      await screen.findByRole('button', { name: 'Wygeneruj adres Atom' }),
    ).toBeEnabled()
    expect(screen.queryByTestId('watchdog-feed-url')).not.toBeInTheDocument()
    expect(
      screen.queryByRole('button', { name: 'Obróć adres' }),
    ).not.toBeInTheDocument()
    expect(screen.queryByRole('button', { name: 'Odwołaj' })).not.toBeInTheDocument()
  })

  it('shows the generated URL once, copies it, and never shows the token after remount', async () => {
    const writeText = vi.fn().mockResolvedValue(undefined)
    const fullUrl = `${window.location.origin}${FEED_PATH}`
    server.use(statusHandler(DISABLED), createdHandler())

    const user = userEvent.setup()
    installClipboard(writeText)
    const first = renderCard()

    await user.click(
      await screen.findByRole('button', { name: 'Wygeneruj adres Atom' }),
    )

    const input = await screen.findByTestId('watchdog-feed-url')
    expect(input).toHaveValue(fullUrl)
    expect(input).toHaveAttribute('readonly')
    expect(
      screen.getByText(
        'Adres zawiera sekret — skopiuj go teraz; po zamknięciu nie będzie pokazany ponownie.',
      ),
    ).toBeInTheDocument()
    expect(toast.success).toHaveBeenCalledWith('Wygenerowano adres Atom.')

    await user.click(screen.getByRole('button', { name: 'Kopiuj' }))
    expect(writeText).toHaveBeenCalledWith(fullUrl)
    expect(toast.success).toHaveBeenCalledWith('Skopiowano adres Atom.')

    first.unmount()
    server.use(
      statusHandler({
        enabled: true,
        created_at: CREATED_AT,
        last_used_at: null,
      }),
    )
    renderCard()

    expect(
      await screen.findByRole('button', { name: 'Obróć adres' }),
    ).toBeInTheDocument()
    expect(screen.queryByTestId('watchdog-feed-url')).not.toBeInTheDocument()
    expect(screen.queryByDisplayValue(fullUrl)).not.toBeInTheDocument()
    expect(document.body).not.toHaveTextContent(TEST_TOKEN)
    expect(screen.getByText('Jeszcze nie użyto')).toBeInTheDocument()
  })

  it('rotates the feed token only after confirming and shows the new URL', async () => {
    const writeText = vi.fn().mockResolvedValue(undefined)
    const fullUrl = `${window.location.origin}${ROTATED_FEED_PATH}`
    let posts = 0
    server.use(
      statusHandler(ENABLED),
      http.post('/api/v1/watchdogs/feed-token', () => {
        posts += 1
        return HttpResponse.json(
          {
            token: ROTATED_TOKEN,
            feed_path: ROTATED_FEED_PATH,
            created_at: '2026-12-13T08:00:00Z',
          },
          { status: 201 },
        )
      }),
    )

    const user = userEvent.setup()
    installClipboard(writeText)
    renderCard()

    await user.click(
      await screen.findByRole('button', { name: 'Obróć adres' }),
    )
    let dialog = await screen.findByRole('alertdialog', {
      name: 'Obróć adres Atom',
    })
    expect(posts).toBe(0)
    await user.click(within(dialog).getByRole('button', { name: 'Anuluj' }))
    expect(screen.queryByRole('alertdialog')).not.toBeInTheDocument()
    expect(posts).toBe(0)

    await user.click(screen.getByRole('button', { name: 'Obróć adres' }))
    dialog = await screen.findByRole('alertdialog', {
      name: 'Obróć adres Atom',
    })
    await user.click(
      within(dialog).getByRole('button', { name: 'Obróć adres' }),
    )

    expect(await screen.findByTestId('watchdog-feed-url')).toHaveValue(fullUrl)
    expect(screen.queryByDisplayValue(`${window.location.origin}${FEED_PATH}`)).not.toBeInTheDocument()
    expect(posts).toBe(1)
    expect(screen.queryByRole('alertdialog')).not.toBeInTheDocument()
    expect(toast.success).toHaveBeenCalledWith(
      'Wygenerowano nowy adres Atom.',
    )
    expect(
      screen.getByText(
        'Adres zawiera sekret — skopiuj go teraz; po zamknięciu nie będzie pokazany ponownie.',
      ),
    ).toBeInTheDocument()
  })

  it('revokes the feed token only after confirming', async () => {
    let deletes = 0
    server.use(
      statusHandler(ENABLED),
      http.delete('/api/v1/watchdogs/feed-token', () => {
        deletes += 1
        return new HttpResponse(null, { status: 204 })
      }),
    )

    const user = userEvent.setup()
    renderCard()

    await user.click(await screen.findByRole('button', { name: 'Odwołaj' }))
    let dialog = await screen.findByRole('alertdialog', {
      name: 'Odwołaj adres Atom',
    })
    expect(deletes).toBe(0)
    await user.click(within(dialog).getByRole('button', { name: 'Anuluj' }))
    expect(screen.queryByRole('alertdialog')).not.toBeInTheDocument()
    expect(deletes).toBe(0)

    await user.click(screen.getByRole('button', { name: 'Odwołaj' }))
    dialog = await screen.findByRole('alertdialog', {
      name: 'Odwołaj adres Atom',
    })
    await user.click(within(dialog).getByRole('button', { name: 'Odwołaj' }))

    expect(
      await screen.findByRole('button', { name: 'Wygeneruj adres Atom' }),
    ).toBeInTheDocument()
    expect(deletes).toBe(1)
    expect(screen.queryByTestId('watchdog-feed-url')).not.toBeInTheDocument()
    expect(screen.queryByRole('alertdialog')).not.toBeInTheDocument()
    expect(toast.success).toHaveBeenCalledWith('Adres Atom został odwołany.')
  })

  it('shows a Polish loading error and recovers on retry without raw backend text', async () => {
    let gets = 0
    server.use(
      http.get('/api/v1/watchdogs/feed-token', () => {
        gets += 1
        if (gets === 1) {
          return HttpResponse.json(
            {
              error: {
                code: 'internal',
                message: 'RAW_BACKEND_SECRET_MESSAGE',
              },
            },
            { status: 500 },
          )
        }
        return HttpResponse.json(DISABLED)
      }),
    )

    const user = userEvent.setup()
    renderCard()

    const alert = await screen.findByRole('alert')
    expect(alert).toHaveTextContent(
      'Wystąpił błąd serwera. Spróbuj ponownie później.',
    )
    expect(alert).not.toHaveTextContent('RAW_BACKEND_SECRET_MESSAGE')

    await user.click(
      within(alert).getByRole('button', { name: 'Spróbuj ponownie' }),
    )

    expect(
      await screen.findByRole('button', { name: 'Wygeneruj adres Atom' }),
    ).toBeInTheDocument()
    expect(gets).toBe(2)
  })

  it('maps generation failures to Polish without leaking raw messages', async () => {
    server.use(
      statusHandler(DISABLED),
      http.post('/api/v1/watchdogs/feed-token', () =>
        HttpResponse.json(
          {
            error: {
              code: 'internal',
              message: 'RAW_GENERATE_FAILURE',
            },
          },
          { status: 500 },
        ),
      ),
    )

    const user = userEvent.setup()
    renderCard()

    await user.click(
      await screen.findByRole('button', { name: 'Wygeneruj adres Atom' }),
    )

    const alert = await screen.findByRole('alert')
    expect(alert).toHaveTextContent(
      'Wystąpił błąd serwera. Spróbuj ponownie później.',
    )
    expect(alert).not.toHaveTextContent('RAW_GENERATE_FAILURE')
    expect(screen.queryByTestId('watchdog-feed-url')).not.toBeInTheDocument()
  })

  it('reports clipboard failures with a Polish error toast', async () => {
    server.use(statusHandler(DISABLED), createdHandler())

    const user = userEvent.setup()
    installClipboard(vi.fn().mockRejectedValue(new Error('denied')))
    renderCard()

    await user.click(
      await screen.findByRole('button', { name: 'Wygeneruj adres Atom' }),
    )
    await screen.findByTestId('watchdog-feed-url')
    await user.click(screen.getByRole('button', { name: 'Kopiuj' }))

    await waitFor(() => {
      expect(toast.error).toHaveBeenCalledWith(
        'Nie udało się skopiować adresu Atom.',
      )
    })
    expect(screen.getByTestId('watchdog-feed-url')).toBeInTheDocument()
  })
})
