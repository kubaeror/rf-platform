import { lazy, Suspense, useState } from 'react'
import type { FormEvent } from 'react'
import { Navigate, useLocation, useNavigate } from 'react-router-dom'
import { Eye, EyeOff, Loader2, RadioTower } from 'lucide-react'

import { Button } from '@/components/ui/button'
import { Card } from '@/components/ui/card'
import { Field } from '@/components/ui/field'
import { Input } from '@/components/ui/input'
import { ApiError } from '@/lib/api'
import { apiErrorMessage } from '@/lib/apiErrors'
import { useAppConfig } from '@/features/config/useAppConfig'
import { ThemeToggle } from '@/theme/ThemeToggle'
import { useAuth } from './useAuth'

const MaintenanceScreen = lazy(() =>
  import('@/features/config/MaintenanceScreen').then((module) => ({
    default: module.MaintenanceScreen,
  })),
)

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

  return apiErrorMessage(error, GENERIC_ERROR)
}

export function LoginPage() {
  const { user, login } = useAuth()
  const { config } = useAppConfig()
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

  if (config.maintenance_mode && user?.role !== 'admin') {
    return (
      <Suspense fallback={<main className="min-h-dvh bg-background" />}>
        <MaintenanceScreen />
      </Suspense>
    )
  }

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
    <main
      data-testid="login-page"
      className="relative flex min-h-dvh w-full min-w-0 flex-col overflow-x-hidden bg-background text-foreground"
    >
      <div
        aria-hidden="true"
        className="pointer-events-none absolute inset-x-0 top-0 h-56 bg-primary/5 sm:h-72"
      />

      <div className="relative flex w-full min-w-0 flex-1 flex-col">
        <div className="flex w-full items-center justify-end px-4 pt-4 sm:px-6">
          <ThemeToggle />
        </div>

        <div className="flex min-h-0 flex-1 items-center justify-center px-4 py-8 sm:px-6">
          <Card className="w-full max-w-md min-w-0 gap-0 overflow-hidden border-border bg-card py-0 shadow-sm">
            <div className="flex min-w-0 items-center gap-3 border-b border-border bg-primary px-5 py-5 text-primary-foreground sm:px-6">
              <span
                aria-hidden="true"
                className="flex size-10 shrink-0 items-center justify-center rounded-lg bg-primary-foreground/15"
              >
                <RadioTower className="size-5" />
              </span>
              <div className="min-w-0">
                <p className="text-sm font-semibold tracking-tight">
                  RF Platform
                </p>
                <p className="text-xs break-words text-primary-foreground/80">
                  Radio, stacje i dane w jednym miejscu.
                </p>
              </div>
            </div>

            <div className="flex min-w-0 flex-col gap-5 p-5 sm:p-6">
              <header className="flex min-w-0 flex-col gap-1">
                <h1 className="text-2xl font-semibold tracking-tight break-words">
                  Zaloguj się
                </h1>
                <p className="text-sm break-words text-muted-foreground">
                  Dostęp tylko dla zaproszonych użytkowników.
                </p>
              </header>

              <form
                className="flex min-w-0 flex-col gap-4"
                aria-label="Formularz logowania"
                onSubmit={handleSubmit}
              >
                <Field id="login-username" label="Nazwa użytkownika" required>
                  {({ id, ...controlProps }) => (
                    <Input
                      {...controlProps}
                      id={id}
                      name="username"
                      autoComplete="username"
                      value={username}
                      onChange={(event) => setUsername(event.target.value)}
                      disabled={isSubmitting}
                    />
                  )}
                </Field>

                <Field id="login-password" label="Hasło" required>
                  {({ id, ...controlProps }) => (
                    <div className="relative min-w-0">
                      <Input
                        {...controlProps}
                        id={id}
                        name="password"
                        type={showPassword ? 'text' : 'password'}
                        autoComplete="current-password"
                        className="pr-12"
                        value={password}
                        onChange={(event) => setPassword(event.target.value)}
                        disabled={isSubmitting}
                      />
                      <Button
                        type="button"
                        variant="ghost"
                        size="icon-sm"
                        className="pointer-coarse:min-h-11 pointer-coarse:min-w-11 absolute top-1/2 right-1 -translate-y-1/2"
                        aria-label={
                          showPassword ? 'Ukryj hasło' : 'Pokaż hasło'
                        }
                        aria-pressed={showPassword}
                        disabled={isSubmitting}
                        onClick={() =>
                          setShowPassword((current) => !current)
                        }
                      >
                        {showPassword ? (
                          <EyeOff aria-hidden="true" />
                        ) : (
                          <Eye aria-hidden="true" />
                        )}
                      </Button>
                    </div>
                  )}
                </Field>

                {error ? (
                  <p
                    role="alert"
                    className="rounded-lg border border-destructive/40 bg-destructive/10 px-3 py-2 text-sm break-words text-destructive"
                  >
                    {error}
                  </p>
                ) : null}

                <Button
                  type="submit"
                  size="lg"
                  disabled={isSubmitting}
                  aria-busy={isSubmitting || undefined}
                  className="w-full"
                >
                  {isSubmitting ? (
                    <>
                      <Loader2 aria-hidden="true" className="animate-spin" />
                      Logowanie…
                    </>
                  ) : (
                    'Zaloguj się'
                  )}
                </Button>
              </form>
            </div>
          </Card>
        </div>
      </div>
    </main>
  )
}
