import { useCallback, useEffect, useMemo } from 'react'
import { useLocation, useNavigate } from 'react-router-dom'
import { CheckCheck, EyeOff, ExternalLink } from 'lucide-react'

import { EmptyState } from '@/components/data/empty-state'
import { ErrorState } from '@/components/data/error-state'
import { LoadingState } from '@/components/data/loading-state'
import { Pagination } from '@/components/data/pagination'
import { QueryState } from '@/components/data/query-state'
import { StatusBadge, type StatusTone } from '@/components/data/status-badge'
import { PageHeader } from '@/components/layout/page-header'
import { Button } from '@/components/ui/button'
import { Checkbox } from '@/components/ui/checkbox'
import { SegmentedControl } from '@/components/ui/segmented-control'
import { alertDeepLink } from '@/features/events/alertDeepLink'
import { armAlertAudio } from '@/features/events/useAlertStream'
import { usePreferences, useUpdatePreferences } from '@/features/preferences/usePreferences'
import { apiErrorMessage } from '@/lib/apiErrors'
import { formatDateTime } from '@/lib/format'
import { labelOf } from '@/lib/labels'
import type { NotificationStatus, NotificationSummary } from '@/types/api'

import {
  buildNotificationsSearch,
  emptyNotificationsSearch,
  isNotificationFilter,
  parseNotificationsSearch,
  type NotificationsSearch,
} from './notificationsSearch'
import {
  NOTIFICATIONS_PAGE_SIZE,
  useDismissNotification,
  useMarkAllNotificationsRead,
  useMarkNotificationRead,
  useNotifications,
} from './useNotifications'

const STATUS_LABELS: Record<NotificationStatus, string> = {
  UNREAD: 'Nieprzeczytane',
  READ: 'Przeczytane',
  DISMISSED: 'Ukryte',
}

function statusTone(status: NotificationStatus): StatusTone {
  if (status === 'UNREAD') return 'info'
  if (status === 'READ') return 'neutral'
  return 'warning'
}

function NotificationPreferencesPanel() {
  const preferences = usePreferences()
  const update = useUpdatePreferences()

  return (
    <section
      data-testid="notification-preferences"
      aria-labelledby="notification-preferences-heading"
      className="flex min-w-0 flex-col gap-3 rounded-xl border border-border bg-card p-4"
    >
      <h2
        id="notification-preferences-heading"
        className="text-base font-semibold break-words"
      >
        Preferencje powiadomień
      </h2>

      {preferences.isPending ? (
        <LoadingState variant="inline" />
      ) : preferences.isError ? (
        <ErrorState
          message={apiErrorMessage(
            preferences.error,
            'Nie udało się pobrać preferencji powiadomień.',
          )}
          onRetry={() => preferences.refetch({ throwOnError: true })}
        />
      ) : preferences.data ? (
        <div className="flex min-w-0 flex-col gap-3 sm:flex-row sm:flex-wrap sm:gap-6">
          <Checkbox
            id="pref-toast-enabled"
            label="Pokazuj powiadomienia toast"
            checked={preferences.data.toast_enabled}
            disabled={update.isPending}
            onCheckedChange={(checked) => {
              update.mutate({ toast_enabled: checked })
            }}
          />
          <Checkbox
            id="pref-sound-enabled"
            label="Dźwięk nowego alertu"
            checked={preferences.data.sound_enabled}
            disabled={update.isPending}
            onCheckedChange={(checked) => {
              if (checked) {
                armAlertAudio()
              }
              update.mutate({ sound_enabled: checked })
            }}
          />
        </div>
      ) : null}

      {update.isError ? (
        <p
          role="alert"
          data-testid="preferences-save-error"
          className="text-sm break-words text-destructive"
        >
          {apiErrorMessage(update.error, 'Nie udało się zapisać preferencji.')}
        </p>
      ) : null}
    </section>
  )
}

function NotificationCard({
  notification,
  onOpen,
  readPending,
  dismissPending,
  onRead,
  onDismiss,
}: {
  notification: NotificationSummary
  onOpen: (notification: NotificationSummary) => void
  readPending: boolean
  dismissPending: boolean
  onRead: (id: string) => void
  onDismiss: (id: string) => void
}) {
  const title = notification.title.trim() || 'Powiadomienie'
  const watchdogName = notification.watchdog_name?.trim()

  return (
    <li
      data-testid="notification-card"
      className="flex min-w-0 flex-col gap-2 rounded-xl border border-border bg-card p-4"
    >
      <div className="flex min-w-0 flex-wrap items-center gap-x-2 gap-y-1 text-xs text-muted-foreground">
        <StatusBadge tone={statusTone(notification.status)}>
          {STATUS_LABELS[notification.status]}
        </StatusBadge>
        <span className="min-w-0 break-words">
          {labelOf('eventType', notification.event_type)}
        </span>
        {watchdogName ? (
          <span className="min-w-0 break-words">Watchdog: {watchdogName}</span>
        ) : null}
        <time
          dateTime={notification.created_at}
          className="whitespace-nowrap"
        >
          {formatDateTime(notification.created_at)}
        </time>
      </div>

      <h3 className="text-sm font-semibold break-words">{title}</h3>
      <p className="text-sm break-words whitespace-pre-wrap text-muted-foreground">
        {notification.body}
      </p>

      <div className="flex min-w-0 flex-wrap items-center gap-2">
        <Button
          type="button"
          variant="outline"
          size="sm"
          onClick={() => onOpen(notification)}
        >
          <ExternalLink aria-hidden="true" />
          Otwórz
        </Button>
        {notification.status === 'UNREAD' ? (
          <Button
            type="button"
            variant="ghost"
            size="sm"
            disabled={readPending}
            onClick={() => onRead(notification.id)}
          >
            <CheckCheck aria-hidden="true" />
            Oznacz jako przeczytane
          </Button>
        ) : null}
        {notification.status !== 'DISMISSED' ? (
          <Button
            type="button"
            variant="ghost"
            size="sm"
            disabled={dismissPending}
            onClick={() => onDismiss(notification.id)}
          >
            <EyeOff aria-hidden="true" />
            Ukryj
          </Button>
        ) : null}
      </div>
    </li>
  )
}

export function NotificationsPage() {
  const location = useLocation()
  const navigate = useNavigate()

  const parsed = useMemo(
    () => parseNotificationsSearch(location.search),
    [location.search],
  )
  const value = parsed.value

  const writeSearch = useCallback(
    (next: NotificationsSearch, options: { replace?: boolean } = {}) => {
      const search = buildNotificationsSearch(next).toString()
      navigate(
        {
          pathname: location.pathname,
          search: search ? `?${search}` : '',
          hash: location.hash,
        },
        { replace: options.replace ?? false },
      )
    },
    [location.hash, location.pathname, navigate],
  )

  useEffect(() => {
    // Only own the query string while the /notifications route is mounted;
    // navigation to another route (e.g. a notification deep link) must not be
    // rewritten by this page's canonicalization effect.
    if (location.pathname !== '/notifications') {
      return
    }

    const canonical = buildNotificationsSearch(value).toString()
    const current = location.search.startsWith('?')
      ? location.search.slice(1)
      : location.search

    if (canonical === current && parsed.invalidKeys.length === 0) {
      return
    }

    navigate(
      {
        pathname: location.pathname,
        search: canonical ? `?${canonical}` : '',
        hash: location.hash,
      },
      { replace: true },
    )
  }, [
    location.hash,
    location.pathname,
    location.search,
    navigate,
    parsed.invalidKeys,
    value,
  ])

  const notifications = useNotifications(value.status, value.page)
  const markRead = useMarkNotificationRead()
  const markAllRead = useMarkAllNotificationsRead()
  const dismiss = useDismissNotification()

  const items = notifications.data?.items ?? []
  const total = notifications.data?.total ?? 0
  const pageCount = Math.max(1, Math.ceil(total / NOTIFICATIONS_PAGE_SIZE))
  const pageOutOfRange =
    notifications.data !== undefined && value.page > pageCount

  useEffect(() => {
    if (
      location.pathname !== '/notifications' ||
      notifications.data === undefined ||
      !pageOutOfRange
    ) {
      return
    }

    writeSearch({ ...value, page: pageCount }, { replace: true })
  }, [
    location.pathname,
    notifications.data,
    pageCount,
    pageOutOfRange,
    value,
    writeSearch,
  ])

  function handleStatusChange(nextValue: string) {
    if (!isNotificationFilter(nextValue) || nextValue === value.status) {
      return
    }
    writeSearch(
      { ...emptyNotificationsSearch(), status: nextValue, page: 1 },
      { replace: true },
    )
  }

  function handleOpen(notification: NotificationSummary) {
    if (notification.status === 'UNREAD') {
      markRead.mutate(notification.id)
    }
    navigate(alertDeepLink(notification))
  }

  // While an out-of-range page is being replaced with the clamped page, keep
  // rendering the loading state instead of flashing the empty list state.
  const queryPending =
    (notifications.isPending && !notifications.data) || pageOutOfRange
  const queryError = notifications.isError && !notifications.data

  return (
    <section
      data-testid="notifications-page"
      aria-label="Powiadomienia"
      className="@container flex min-w-0 flex-col gap-4"
    >
      <PageHeader
        title="Powiadomienia"
        description="Alerty z Twoich watchdogów, centrum przeczytanych powiadomień i ustawienia dostarczania."
      />

      <NotificationPreferencesPanel />

      <section
        aria-labelledby="notifications-list-heading"
        className="flex min-w-0 flex-col gap-3"
      >
        <h2
          id="notifications-list-heading"
          className="text-base font-semibold break-words"
        >
          Lista powiadomień
        </h2>

        <div className="flex min-w-0 flex-wrap items-center justify-between gap-2">
          <SegmentedControl
            ariaLabel="Filtr powiadomień"
            value={value.status}
            onValueChange={handleStatusChange}
            options={[
              { value: 'unread', label: 'Nieprzeczytane' },
              { value: 'all', label: 'Wszystkie' },
              { value: 'dismissed', label: 'Ukryte' },
            ]}
            className="min-w-0 max-w-full flex-wrap justify-start"
          />

          {value.status === 'unread' ? (
            <Button
              type="button"
              variant="outline"
              size="sm"
              disabled={queryPending || markAllRead.isPending || total === 0}
              onClick={() => markAllRead.mutate()}
            >
              <CheckCheck aria-hidden="true" />
              Oznacz wszystkie jako przeczytane
            </Button>
          ) : null}
        </div>

        <QueryState
          isPending={queryPending}
          isError={queryError}
          error={notifications.error}
          onRetry={() => notifications.refetch({ throwOnError: true })}
          errorFallback="Nie udało się pobrać powiadomień."
          isEmpty={
            !queryPending &&
            !queryError &&
            !pageOutOfRange &&
            items.length === 0
          }
          loading={<LoadingState variant="cards" />}
          empty={
            <EmptyState
              title="Brak powiadomień"
              description={
                value.status === 'unread'
                  ? 'Wszystkie powiadomienia są przeczytane lub ukryte.'
                  : value.status === 'dismissed'
                    ? 'Żadne powiadomienie nie zostało ukryte.'
                    : 'Nie masz jeszcze powiadomień z watchdogów.'
              }
            />
          }
        >
          <div className="flex min-w-0 flex-col gap-3">
            {notifications.isError ? (
              <ErrorState
                message="Nie udało się odświeżyć powiadomień. Pokazuję ostatnie znane dane."
                onRetry={() => notifications.refetch({ throwOnError: true })}
              />
            ) : null}

            <ul
              data-testid="notifications-list"
              className="flex min-w-0 flex-col gap-3"
            >
              {items.map((notification) => (
                <NotificationCard
                  key={notification.id}
                  notification={notification}
                  onOpen={handleOpen}
                  readPending={
                    markRead.isPending && markRead.variables === notification.id
                  }
                  dismissPending={
                    dismiss.isPending && dismiss.variables === notification.id
                  }
                  onRead={(id) => markRead.mutate(id)}
                  onDismiss={(id) => dismiss.mutate(id)}
                />
              ))}
            </ul>

            {notifications.data && total > 0 ? (
              <Pagination
                page={value.page}
                pageCount={pageCount}
                total={total}
                onPageChange={(page) => writeSearch({ ...value, page })}
                disabled={notifications.isFetching}
              />
            ) : null}
          </div>
        </QueryState>
      </section>
    </section>
  )
}

