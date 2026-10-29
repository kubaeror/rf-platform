import { useState } from 'react'
import type { FormEvent } from 'react'
import { Navigate, useLocation, useNavigate } from 'react-router-dom'
import { Eye, EyeOff, Loader2 } from 'lucide-react'

import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { Label } from '@/components/ui/label'
import { ApiError } from '@/lib/api'
import { useAuth } from './useAuth'

const INVALID_CREDENTIALS = 'Nieprawidłowa nazwa użytkownika lub hasło'
const RATE_LIMITED = 'Zbyt wiele prób logowania. Spróbuj ponownie później.'
const GENERIC_ERROR = 'Nie udało się zalogować. Spróbuj ponownie.'

function safeReturnTo(value: string | null): string {
  if (
    !value ||
    !value.startsWith('/') ||
    value.startsWith('//') ||
    value.includes('\\')
  ) {
    return '/map'
  }

  try {
    const origin =
      typeof window === 'undefined'
        ? 'http://localhost'
        : window.location.origin
    const target = new URL(value, origin)

    if (target.origin !== origin) {
      return '/map'
    }
  } catch {
    return '/map'
  }

  return value
}

function loginErrorMessage(error: unknown): string {
  if (error instanceof ApiError) {
    if (error.status === 401) {
      return INVALID_CREDENTIALS
    }
    if (error.status === 429) {
      return RATE_LIMITED
    }
  }

  return GENERIC_ERROR
}

export function LoginPage() {
  const { user, login } = useAuth()
  const navigate = useNavigate()
  const location = useLocation()
  const returnTo = safeReturnTo(
    new URLSearchParams(location.search).get('returnTo'),
  )

  const [username, setUsername] = useState('')
  const [password, setPassword] = useState('')
  const [showPassword, setShowPassword] = useState(false)
  const [error, setError] = useState<string | null>(null)
  const [isSubmitting, setIsSubmitting] = useState(false)

  if (user) {
    return <Navigate to={returnTo} replace />
  }

  async function handleSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()
    setError(null)
    setIsSubmitting(true)

    try {
      await login(username, password)
      navigate(returnTo, { replace: true })
    } catch (caught) {
      setError(loginErrorMessage(caught))
    } finally {
      setIsSubmitting(false)
    }
  }

  return (
    <section
      data-testid="login-page"
      className="flex min-h-dvh flex-1 items-center justify-center bg-background p-6 text-foreground"
    >
      <div className="w-full max-w-sm rounded-xl border border-border bg-card p-6 shadow-sm">
        <header className="mb-6 space-y-1">
          <p className="text-xs font-medium tracking-wide text-muted-foreground uppercase">
            RF Platform
          </p>
          <h1 className="text-xl font-semibold tracking-tight">Zaloguj się</h1>
          <p className="text-sm text-muted-foreground">
            Dostęp tylko dla zaproszonych użytkowników.
          </p>
        </header>

        <form
          className="grid gap-4"
          aria-label="Formularz logowania"
          onSubmit={handleSubmit}
        >
          <div className="grid gap-1.5">
            <Label htmlFor="login-username">Nazwa użytkownika</Label>
            <Input
              id="login-username"
              name="username"
              autoComplete="username"
              autoFocus
              value={username}
              onChange={(event) => setUsername(event.target.value)}
              disabled={isSubmitting}
              required
            />
          </div>

          <div className="grid gap-1.5">
            <Label htmlFor="login-password">Hasło</Label>
            <div className="relative">
              <Input
                id="login-password"
                name="password"
                type={showPassword ? 'text' : 'password'}
                autoComplete="current-password"
                className="pr-9"
                value={password}
                onChange={(event) => setPassword(event.target.value)}
                disabled={isSubmitting}
                required
              />
              <Button
                type="button"
                variant="ghost"
                size="icon-sm"
                className="absolute top-1/2 right-0.5 -translate-y-1/2"
                aria-label={showPassword ? 'Ukryj hasło' : 'Pokaż hasło'}
                onClick={() => setShowPassword((current) => !current)}
              >
                {showPassword ? <EyeOff /> : <Eye />}
              </Button>
            </div>
          </div>

          {error ? (
            <p
              role="alert"
              className="rounded-lg border border-destructive/40 bg-destructive/10 px-3 py-2 text-sm text-destructive"
            >
              {error}
            </p>
          ) : null}

          <Button type="submit" disabled={isSubmitting} className="w-full">
            {isSubmitting ? (
              <>
                <Loader2 className="animate-spin" />
                Logowanie…
              </>
            ) : (
              'Zaloguj się'
            )}
          </Button>
        </form>
      </div>
    </section>
  )
}
