import { act, render, screen, waitFor } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { describe, expect, it, vi } from 'vitest'

import { ApiError } from '@/lib/api'

import { EmptyState } from '../empty-state'
import { ErrorState } from '../error-state'
import { LoadingState } from '../loading-state'
import { QueryState } from '../query-state'

describe('LoadingState', () => {
  it.each(['default', 'table', 'cards', 'detail', 'inline'] as const)(
    'renders an accessible skeleton loading region for the %s variant',
    (variant) => {
      const { container } = render(<LoadingState variant={variant} />)

      const status = screen.getByRole('status', { name: 'Ładowanie…' })
      expect(status).toHaveAttribute('aria-busy', 'true')
      expect(status).toHaveAttribute('data-variant', variant)
      expect(
        container.querySelectorAll('[data-slot="skeleton"]').length,
      ).toBeGreaterThan(0)
    },
  )

  it('uses the default variant when none is provided', () => {
    render(<LoadingState />)
    expect(screen.getByRole('status')).toHaveAttribute(
      'data-variant',
      'default',
    )
  })
})

describe('EmptyState', () => {
  it('renders the title, description, and action in a status region', async () => {
    const user = userEvent.setup()
    const onClick = vi.fn()

    render(
      <EmptyState
        title="Brak wyników"
        description="Zmień filtry, aby zobaczyć dane."
        action={
          <button type="button" onClick={onClick}>
            Wyczyść
          </button>
        }
      />,
    )

    expect(screen.getByRole('status')).toBeInTheDocument()
    expect(screen.getByText('Brak wyników')).toBeInTheDocument()
    expect(
      screen.getByText('Zmień filtry, aby zobaczyć dane.'),
    ).toBeInTheDocument()
    await user.click(screen.getByRole('button', { name: 'Wyczyść' }))
    expect(onClick).toHaveBeenCalledTimes(1)
  })

  it('can omit its live-region role when an outer alert already announces it', () => {
    render(<EmptyState role="none" title="Brak wyników" />)

    expect(screen.getByText('Brak wyników')).toBeInTheDocument()
    expect(screen.queryByRole('status')).not.toBeInTheDocument()
  })
})

describe('ErrorState', () => {
  it('has an alert region and a real 44px retry button with the default label', async () => {
    const user = userEvent.setup()
    const onRetry = vi.fn()

    render(<ErrorState message="Nie udało się pobrać danych." onRetry={onRetry} />)

    expect(screen.getByRole('alert')).toHaveTextContent(
      'Nie udało się pobrać danych.',
    )
    const retry = screen.getByRole('button', { name: 'Spróbuj ponownie' })
    expect(retry.tagName).toBe('BUTTON')
    expect(retry).toHaveClass(
      'pointer-coarse:min-h-11',
      'pointer-coarse:min-w-11',
    )

    await user.click(retry)
    expect(onRetry).toHaveBeenCalledTimes(1)
  })

  it('supports a custom retry label and omits the button without onRetry', () => {
    const { rerender } = render(
      <ErrorState
        message="Błąd"
        onRetry={() => {}}
        retryLabel="Odśwież"
      />,
    )
    expect(screen.getByRole('button', { name: 'Odśwież' })).toBeInTheDocument()

    rerender(<ErrorState message="Błąd" />)
    expect(screen.queryByRole('button')).not.toBeInTheDocument()
  })

  it('disables the retry button while an async retry is pending and prevents double clicks', async () => {
    let release!: () => void
    const pending = new Promise<void>((resolve) => {
      release = resolve
    })
    const onRetry = vi.fn(() => pending)
    const user = userEvent.setup()

    render(<ErrorState message="Błąd" onRetry={onRetry} />)

    const retry = screen.getByRole('button', { name: 'Spróbuj ponownie' })
    await user.click(retry)

    expect(onRetry).toHaveBeenCalledTimes(1)
    expect(retry).toBeDisabled()
    expect(retry).toHaveAttribute('aria-busy', 'true')
    await user.click(retry)
    expect(onRetry).toHaveBeenCalledTimes(1)

    await act(async () => {
      release()
    })

    await waitFor(() => expect(retry).toBeEnabled())
    expect(retry).not.toHaveAttribute('aria-busy')
  })

  it('catches a rejected retry promise, shows a Polish fallback and re-enables retry', async () => {
    const onRetry = vi
      .fn<() => Promise<void>>()
      .mockRejectedValueOnce(new Error('internal retry failure'))
      .mockResolvedValueOnce(undefined)
    const user = userEvent.setup()

    render(<ErrorState message="Błąd" onRetry={onRetry} />)

    const retry = screen.getByRole('button', { name: 'Spróbuj ponownie' })
    await user.click(retry)

    await waitFor(() => expect(retry).toBeEnabled())
    expect(screen.getByRole('alert')).toHaveTextContent(
      'Nie udało się ponowić próby. Spróbuj ponownie.',
    )
    expect(screen.getByRole('alert')).not.toHaveTextContent(
      'internal retry failure',
    )

    await user.click(retry)
    await waitFor(() => expect(retry).toBeEnabled())
    expect(onRetry).toHaveBeenCalledTimes(2)
    expect(
      screen.queryByText('Nie udało się ponowić próby. Spróbuj ponownie.'),
    ).not.toBeInTheDocument()
  })
})

describe('QueryState', () => {
  function StateMatrix({
    isPending,
    isError,
    isEmpty,
    error,
    onRetry = () => {},
  }: {
    isPending: boolean
    isError: boolean
    isEmpty?: boolean
    error?: unknown
    onRetry?: () => void
  }) {
    return (
      <QueryState
        isPending={isPending}
        isError={isError}
        error={error}
        onRetry={onRetry}
        isEmpty={isEmpty}
      >
        <p>Zawartość danych</p>
      </QueryState>
    )
  }

  it('shows the default skeleton when pending and hides error, empty, and children', () => {
    render(
      <QueryState
        isPending
        isError
        error={new ApiError(500, 'internal', 'raw English failure')}
        onRetry={() => {}}
        isEmpty
        empty={<p>Pusty widok</p>}
      >
        <p>Zawartość danych</p>
      </QueryState>,
    )

    expect(screen.getByRole('status', { name: 'Ładowanie…' })).toBeInTheDocument()
    expect(screen.queryByRole('alert')).not.toBeInTheDocument()
    expect(screen.queryByText('Pusty widok')).not.toBeInTheDocument()
    expect(screen.queryByText('Zawartość danych')).not.toBeInTheDocument()
  })

  it('renders custom loading content while pending', () => {
    render(
      <QueryState
        isPending
        isError={false}
        error={null}
        loading={<LoadingState variant="table" />}
      >
        <p>Zawartość danych</p>
      </QueryState>,
    )

    expect(
      screen.getByRole('status', { name: 'Ładowanie…' }),
    ).toHaveAttribute('data-variant', 'table')
    expect(screen.queryByText('Zawartość danych')).not.toBeInTheDocument()
  })

  it('shows the Polish mapped error and retry, never empty or children', async () => {
    const user = userEvent.setup()
    const onRetry = vi.fn()

    render(
      <QueryState
        isPending={false}
        isError
        error={new ApiError(500, 'internal', 'raw English failure')}
        onRetry={onRetry}
        isEmpty
        empty={<p>Pusty widok</p>}
      >
        <p>Zawartość danych</p>
      </QueryState>,
    )

    const alert = screen.getByRole('alert')
    expect(alert).toHaveTextContent(
      'Wystąpił błąd serwera. Spróbuj ponownie później.',
    )
    expect(alert).not.toHaveTextContent('raw English failure')
    expect(screen.queryByText('Pusty widok')).not.toBeInTheDocument()
    expect(screen.queryByText('Zawartość danych')).not.toBeInTheDocument()

    await user.click(screen.getByRole('button', { name: 'Spróbuj ponownie' }))
    expect(onRetry).toHaveBeenCalledTimes(1)
  })

  it('uses a Polish fallback error message for unknown errors', () => {
    render(
      <StateMatrix
        isPending={false}
        isError
        error={new Error('raw English network failure')}
      />,
    )

    const alert = screen.getByRole('alert')
    expect(alert).toHaveTextContent('Nie udało się pobrać danych.')
    expect(alert).not.toHaveTextContent('raw English network failure')
  })

  it('shows the default or custom empty state only when not pending or errored', () => {
    const { rerender } = render(
      <StateMatrix isPending={false} isError={false} isEmpty />,
    )

    expect(screen.getByRole('status')).toHaveTextContent('Brak danych')
    expect(screen.queryByText('Zawartość danych')).not.toBeInTheDocument()

    rerender(
      <QueryState
        isPending={false}
        isError={false}
        error={null}
        isEmpty
        empty={<EmptyState title="Brak źródeł" />}
      >
        <p>Zawartość danych</p>
      </QueryState>,
    )

    expect(screen.getByText('Brak źródeł')).toBeInTheDocument()
    expect(screen.queryByText('Zawartość danych')).not.toBeInTheDocument()
  })

  it('renders children when there is data', () => {
    render(<StateMatrix isPending={false} isError={false} isEmpty={false} />)

    expect(screen.getByText('Zawartość danych')).toBeInTheDocument()
    expect(screen.queryByRole('alert')).not.toBeInTheDocument()
    expect(screen.queryByRole('status')).not.toBeInTheDocument()
  })
})
