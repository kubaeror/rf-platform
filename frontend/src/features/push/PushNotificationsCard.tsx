import { useEffect, useState } from 'react'
import { useQueryClient } from '@tanstack/react-query'
import { toast } from 'sonner'

import { ErrorState } from '@/components/data/error-state'
import { LoadingState } from '@/components/data/loading-state'
import { QueryState } from '@/components/data/query-state'
import { Button } from '@/components/ui/button'
import { apiErrorMessage } from '@/lib/apiErrors'
import { formatDateTime } from '@/lib/format'
import { useWatchdogs, useTestWatchdog } from '@/features/watchdogs/useWatchdogs'
import {
  PUSH_MESSAGES,
  PushError,
  currentNotificationPermission,
  hasLocalPushSubscription,
  isPushSupported,
  pushErrorMessage,
  subscribeToPush,
  unsubscribeFromPush,
} from './push'
import {
  PUSH_SUBSCRIPTIONS_QUERY_KEY,
  usePushConfig,
  usePushSubscriptions,
} from './usePush'

type LocalSubscriptionState = 'checking' | 'active' | 'inactive'

function latestTimestamp(values: Array<string | null>): string | null {
  let latest: string | null = null
  let latestTime = Number.NEGATIVE_INFINITY

  for (const value of values) {
    if (!value) {
      continue
    }
    const time = Date.parse(value)
    if (!Number.isNaN(time) && time > latestTime) {
      latestTime = time
      latest = value
    }
  }

  return latest
}

function EnablePushAction({
  description,
  enabling,
  onEnable,
}: {
  description: string
  enabling: boolean
  onEnable: () => void
}) {
  return (
    <div className="flex min-w-0 flex-col items-start gap-3">
      <p className="text-sm break-words text-muted-foreground">{description}</p>
      <Button type="button" disabled={enabling} onClick={onEnable}>
        {enabling ? 'Włączanie…' : 'Włącz powiadomienia w przeglądarce'}
      </Button>
      <p role="note" className="text-xs break-words text-muted-foreground">
        {PUSH_MESSAGES.securityNote}
      </p>
    </div>
  )
}

function GrantedPushPanel({ onUnsubscribed }: { onUnsubscribed: () => void }) {
  const subscriptionsQuery = usePushSubscriptions()
  const watchdogsQuery = useWatchdogs()
  const testWatchdog = useTestWatchdog()
  const queryClient = useQueryClient()
  const [unsubscribing, setUnsubscribing] = useState(false)

  const subscriptions = subscriptionsQuery.data?.items ?? []
  const latestSuccess = latestTimestamp(
    subscriptions.map((item) => item.last_success_at),
  )
  const latestFailure = latestTimestamp(
    subscriptions.map((item) => item.last_failure_at),
  )
  const activeWebpushWatchdog = (watchdogsQuery.data?.items ?? []).find(
    (watchdog) => watchdog.channel_type === 'WEBPUSH' && watchdog.is_active,
  )

  async function handleTest() {
    if (!activeWebpushWatchdog) {
      return
    }

    try {
      await testWatchdog.mutateAsync(activeWebpushWatchdog.id)
      toast.success('Testowe powiadomienie zakolejkowane.')
    } catch (error) {
      toast.error(apiErrorMessage(error, PUSH_MESSAGES.testFallback))
    }
  }

  async function handleUnsubscribe() {
    setUnsubscribing(true)
    try {
      await unsubscribeFromPush({ deleteServer: true })
      toast.success('Powiadomienia na tym urządzeniu zostały wyłączone.')
    } catch (error) {
      // The browser subscription is removed before the server cleanup call, so
      // the device is locally disabled even when the API delete failed.
      toast.error(
        error instanceof PushError
          ? PUSH_MESSAGES.unsubscribeFallback
          : apiErrorMessage(error, PUSH_MESSAGES.unsubscribeFallback),
      )
    } finally {
      setUnsubscribing(false)
    }

    onUnsubscribed()
    await queryClient
      .invalidateQueries({ queryKey: PUSH_SUBSCRIPTIONS_QUERY_KEY })
      .catch(() => undefined)
  }

  return (
    <QueryState
      isPending={subscriptionsQuery.isPending}
      isError={subscriptionsQuery.isError}
      error={subscriptionsQuery.error}
      onRetry={() => subscriptionsQuery.refetch({ throwOnError: true })}
      errorFallback="Nie udało się pobrać subskrypcji powiadomień."
      loading={<LoadingState variant="inline" />}
    >
      <div className="flex min-w-0 flex-col gap-3">
        <dl className="grid gap-2 text-sm sm:grid-cols-3">
          <div className="flex min-w-0 flex-wrap gap-1">
            <dt className="text-muted-foreground">Liczba subskrypcji:</dt>
            <dd data-testid="push-subscription-count">
              {subscriptions.length}
            </dd>
          </div>
          <div className="flex min-w-0 flex-wrap gap-1">
            <dt className="text-muted-foreground">Ostatni sukces:</dt>
            <dd data-testid="push-last-success">
              {latestSuccess
                ? formatDateTime(latestSuccess)
                : 'Jeszcze nie wysłano'}
            </dd>
          </div>
          <div className="flex min-w-0 flex-wrap gap-1">
            <dt className="text-muted-foreground">Ostatni błąd:</dt>
            <dd data-testid="push-last-failure">
              {latestFailure ? formatDateTime(latestFailure) : 'Brak'}
            </dd>
          </div>
        </dl>

        <div className="flex min-w-0 flex-col gap-2">
          {watchdogsQuery.isPending ? (
            <LoadingState variant="inline" />
          ) : watchdogsQuery.isError ? (
            <ErrorState
              message={apiErrorMessage(
                watchdogsQuery.error,
                'Nie udało się pobrać listy watchdogów.',
              )}
              onRetry={() =>
                watchdogsQuery.refetch({ throwOnError: true })
              }
            />
          ) : null}
          <div className="flex min-w-0 flex-wrap items-center gap-2">
            {!watchdogsQuery.isPending && !watchdogsQuery.isError ? (
              activeWebpushWatchdog ? (
                <Button
                  type="button"
                  size="sm"
                  disabled={testWatchdog.isPending}
                  onClick={() => void handleTest()}
                >
                  Wyślij testowe powiadomienie
                </Button>
              ) : (
                <p className="text-sm break-words text-muted-foreground">
                  {PUSH_MESSAGES.createWatchdogHint}
                </p>
              )
            ) : null}
            <Button
              type="button"
              variant="outline"
              size="sm"
              disabled={unsubscribing}
              onClick={() => void handleUnsubscribe()}
            >
              {unsubscribing ? 'Wyłączanie…' : 'Wyłącz na tym urządzeniu'}
            </Button>
          </div>
        </div>

        <p role="note" className="text-xs break-words text-muted-foreground">
          {PUSH_MESSAGES.securityNote}
        </p>
      </div>
    </QueryState>
  )
}

function SupportedPushCard() {
  const configQuery = usePushConfig()
  const queryClient = useQueryClient()
  const [permission, setPermission] = useState<NotificationPermission>(() =>
    currentNotificationPermission(),
  )
  const [localState, setLocalState] = useState<LocalSubscriptionState>(() =>
    currentNotificationPermission() === 'granted' ? 'checking' : 'inactive',
  )
  const [enabling, setEnabling] = useState(false)
  const configEnabled = configQuery.data?.enabled === true

  useEffect(() => {
    if (!configEnabled || permission !== 'granted' || localState !== 'checking') {
      return
    }

    let cancelled = false
    void hasLocalPushSubscription().then((active) => {
      if (!cancelled) {
        setLocalState(active ? 'active' : 'inactive')
      }
    })

    return () => {
      cancelled = true
    }
  }, [configEnabled, permission, localState])

  async function handleEnable() {
    setEnabling(true)
    try {
      const key = configQuery.data?.vapid_public_key
      if (!key) {
        throw new PushError(
          'invalid_vapid_key',
          'WebPush public key is unavailable',
        )
      }
      await subscribeToPush(key)
      setPermission('granted')
      setLocalState('active')
      toast.success('Powiadomienia w przeglądarce zostały włączone.')
      await queryClient.invalidateQueries({
        queryKey: PUSH_SUBSCRIPTIONS_QUERY_KEY,
      })
    } catch (error) {
      const permissionDenied =
        (error instanceof PushError && error.code === 'permission_denied') ||
        currentNotificationPermission() === 'denied'

      if (permissionDenied) {
        setPermission('denied')
      } else if (isPushSupported()) {
        setPermission(
          currentNotificationPermission() === 'granted'
            ? 'granted'
            : 'default',
        )
      }
      // A failed registration (or dismissed prompt) leaves the enable action
      // available so the user can retry without a granted-only dead end.
      setLocalState('inactive')
      toast.error(pushErrorMessage(error))
    } finally {
      setEnabling(false)
    }
  }

  return (
    <QueryState
      isPending={configQuery.isPending}
      isError={configQuery.isError}
      error={configQuery.error}
      onRetry={() => configQuery.refetch({ throwOnError: true })}
      errorFallback="Nie udało się pobrać konfiguracji powiadomień."
      loading={<LoadingState variant="inline" />}
    >
      {configQuery.data?.enabled === false ? (
        <p className="text-sm break-words text-muted-foreground">
          {PUSH_MESSAGES.disabled}
        </p>
      ) : permission === 'denied' ? (
        <p className="text-sm break-words text-muted-foreground">
          {PUSH_MESSAGES.denied}
        </p>
      ) : permission === 'granted' && localState === 'checking' ? (
        <LoadingState variant="inline" />
      ) : permission === 'granted' && localState === 'active' ? (
        <GrantedPushPanel
          onUnsubscribed={() => {
            setLocalState('inactive')
          }}
        />
      ) : (
        <EnablePushAction
          description={
            permission === 'default'
              ? 'Włącz powiadomienia, aby otrzymywać alerty watchdoga na tym urządzeniu.'
              : 'Powiadomienia na tym urządzeniu są wyłączone. Włącz je ponownie, aby otrzymywać alerty.'
          }
          enabling={enabling}
          onEnable={() => void handleEnable()}
        />
      )}
    </QueryState>
  )
}

/**
 * Browser WebPush subscription management card on `/watchdogs`. Keeps the
 * browser-only capability check outside the API-backed subtree so insecure or
 * unsupported browsers never trigger push requests.
 */
export function PushNotificationsCard() {
  return (
    <section
      data-testid="push-notifications-card"
      aria-labelledby="push-notifications-title"
      className="flex min-w-0 flex-col gap-3 rounded-xl border border-border bg-card p-4"
    >
      <div className="flex min-w-0 flex-col gap-1">
        <h2 id="push-notifications-title" className="text-base font-semibold">
          Powiadomienia przeglądarki
        </h2>
        <p className="text-sm break-words text-muted-foreground">
          Otrzymuj alerty watchdoga bezpośrednio w przeglądarce lub
          zainstalowanej aplikacji RF Platform. Powiadomienia wymagają
          połączenia HTTPS.
        </p>
      </div>

      {isPushSupported() ? (
        <SupportedPushCard />
      ) : (
        <p className="text-sm break-words text-muted-foreground">
          {PUSH_MESSAGES.unsupported}
        </p>
      )}
    </section>
  )
}
