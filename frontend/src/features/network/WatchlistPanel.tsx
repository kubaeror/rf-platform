import { useState, type FormEvent } from 'react'
import { Link } from 'react-router-dom'

import {
  DataTable,
  type DataTableColumn,
} from '@/components/data/data-table'
import { EmptyState } from '@/components/data/empty-state'
import { ErrorState } from '@/components/data/error-state'
import { LoadingState } from '@/components/data/loading-state'
import { QueryState } from '@/components/data/query-state'
import { Button } from '@/components/ui/button'
import { Field } from '@/components/ui/field'
import { Input } from '@/components/ui/input'
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from '@/components/ui/select'
import { ApiError } from '@/lib/api'
import { apiErrorMessage } from '@/lib/apiErrors'
import { formatDateTime } from '@/lib/format'
import { watchdogChannelLabel } from '@/lib/watchdogLabels'
import type { NetworkWatchlistItem, WatchdogSummary } from '@/types/api'

import { NetworkNote } from './CountryFilterField'
import {
  WATCHLIST_CHANGE_FILTERS,
  WATCHLIST_ENTITY_TYPES,
  WATCHLIST_LIMIT,
  canonicalizeWatchlistEntityKey,
  watchlistEntityKeyHint,
  watchlistEntityTypeLabel,
  watchlistFilterLabel,
} from './network'
import {
  useCreateNetworkWatchlist,
  useDeleteNetworkWatchlist,
  useNetworkWatchdogs,
  useNetworkWatchlist,
} from './useNetwork'

export const WATCHLIST_NO_CHANNEL_MESSAGE =
  'Brak kanału powiadomień — dodaj w Watchdogach'

export const WATCHLIST_KEY_ERROR_MESSAGE =
  'Podaj poprawny klucz encji dla wybranego typu.'

export const WATCHLIST_COVERAGE_COUNTRY_MESSAGE =
  'Alerty pokrycia są dostępne tylko dla kraju z kodem ISO2 — zmiana pokrycia nie obsługuje miasta.'

function addWatchlistErrorMessage(error: unknown): string {
  if (error instanceof ApiError) {
    switch (error.status) {
      case 409:
        return 'Nie udało się dodać wpisu — wpis już istnieje lub osiągnięto limit 50 aktywnych wpisów.'
      case 404:
        return 'Nie znaleziono wybranego kanału powiadomień lub wpisu watchlisty.'
      case 400:
        return 'Nieprawidłowe dane watchlisty. Sprawdź kanał, typ encji, identyfikator i filtr.'
      case 403:
        return 'Brak uprawnień lub nieprawidłowy token CSRF. Odśwież stronę i spróbuj ponownie.'
      default:
        break
    }
  }
  return apiErrorMessage(error, 'Nie udało się dodać wpisu do watchlisty.')
}

function deleteWatchlistErrorMessage(error: unknown): string {
  if (error instanceof ApiError) {
    switch (error.status) {
      case 404:
        return 'Nie znaleziono wpisu watchlisty — mógł już zostać usunięty.'
      case 403:
        return 'Brak uprawnień lub nieprawidłowy token CSRF. Odśwież stronę i spróbuj ponownie.'
      default:
        break
    }
  }
  return apiErrorMessage(error, 'Nie udało się usunąć wpisu watchlisty.')
}

function channelLabel(watchdog: WatchdogSummary): string {
  return `${watchdog.name} (${watchdogChannelLabel(watchdog.channel_type)})`
}

function watchlistChannelText(
  item: NetworkWatchlistItem,
  watchdogs: readonly WatchdogSummary[],
): string {
  const watchdog = watchdogs.find((entry) => entry.id === item.watchdog_id)
  return watchdog ? channelLabel(watchdog) : 'Kanał niedostępny'
}

/**
 * History watchlist editor: picks an existing user notification channel
 * (watchdog), a canonical entity type/key and change filter, lists active
 * entries, and adds/deletes them through CSRF-protected API hooks.
 */
export function WatchlistPanel() {
  const watchdogsQuery = useNetworkWatchdogs()
  const watchlistQuery = useNetworkWatchlist()
  const createMutation = useCreateNetworkWatchlist()
  const deleteMutation = useDeleteNetworkWatchlist()

  const watchdogs = watchdogsQuery.data?.items ?? []
  const items = watchlistQuery.data ?? []

  const [selectedWatchdogId, setSelectedWatchdogId] = useState('')
  const [entityType, setEntityType] = useState<string>('COUNTRY')
  const [entityKey, setEntityKey] = useState('')
  const [changeFilter, setChangeFilter] = useState<string>('ANY')
  const [formError, setFormError] = useState<string | null>(null)
  const [statusMessage, setStatusMessage] = useState<string | null>(null)
  const [deletingId, setDeletingId] = useState<number | null>(null)

  const effectiveWatchdogId = watchdogs.some(
    (watchdog) => watchdog.id === selectedWatchdogId,
  )
    ? selectedWatchdogId
    : (watchdogs[0]?.id ?? '')

  const coverageUnsupported =
    changeFilter === 'COVERAGE_CHANGED' && entityType !== 'COUNTRY'
  const atLimit = items.length >= WATCHLIST_LIMIT
  const submitDisabled =
    watchdogsQuery.isPending ||
    watchdogs.length === 0 ||
    effectiveWatchdogId === '' ||
    createMutation.isPending ||
    atLimit ||
    coverageUnsupported

  function handleSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()
    setStatusMessage(null)
    if (submitDisabled) {
      return
    }
    if (coverageUnsupported) {
      setFormError(null)
      return
    }
    const canonicalKey = canonicalizeWatchlistEntityKey(entityType, entityKey)
    if (canonicalKey === null) {
      setFormError(WATCHLIST_KEY_ERROR_MESSAGE)
      return
    }
    setFormError(null)
    createMutation.mutate(
      {
        watchdog_id: effectiveWatchdogId,
        entity_type: entityType,
        entity_key: canonicalKey,
        change_filter: changeFilter,
      },
      {
        onSuccess: () => {
          setStatusMessage('Dodano wpis do watchlisty.')
          setEntityKey('')
        },
        onError: (error) => {
          setFormError(addWatchlistErrorMessage(error))
        },
      },
    )
  }

  function handleDelete(item: NetworkWatchlistItem) {
    setStatusMessage(null)
    setFormError(null)
    setDeletingId(item.id)
    deleteMutation.mutate(item.id, {
      onSuccess: () => {
        setStatusMessage('Usunięto wpis z watchlisty.')
      },
      onError: (error) => {
        setFormError(deleteWatchlistErrorMessage(error))
      },
      onSettled: () => {
        setDeletingId(null)
      },
    })
  }

  const columns: DataTableColumn<NetworkWatchlistItem>[] = [
    {
      id: 'channel',
      header: 'Kanał',
      mobile: 'title',
      cell: (row) => (
        <span className="font-medium break-words">
          {watchlistChannelText(row, watchdogs)}
        </span>
      ),
    },
    {
      id: 'entity',
      header: 'Encja',
      mobile: 'meta',
      cell: (row) => (
        <div className="flex min-w-0 flex-col gap-0.5">
          <span className="break-words">
            {watchlistEntityTypeLabel(row.entity_type)}
          </span>
          <span className="text-xs break-words text-muted-foreground">
            {row.entity_key}
          </span>
        </div>
      ),
    },
    {
      id: 'filter',
      header: 'Filtr',
      mobile: 'body',
      cell: (row) => watchlistFilterLabel(row.change_filter),
    },
    {
      id: 'created',
      header: 'Dodano',
      mobile: 'meta',
      cell: (row) => formatDateTime(row.created_at),
    },
    {
      id: 'actions',
      header: 'Akcja',
      mobile: 'actions',
      cell: (row) => (
        <Button
          type="button"
          variant="outline"
          size="sm"
          disabled={deletingId === row.id}
          aria-label={`Usuń wpis watchlisty: ${watchlistEntityTypeLabel(row.entity_type)} ${row.entity_key}`}
          onClick={() => handleDelete(row)}
        >
          {deletingId === row.id ? 'Usuwanie…' : 'Usuń'}
        </Button>
      ),
    },
  ]

  return (
    <section
      data-testid="network-watchlist"
      aria-label="Watchlista powiadomień"
      className="flex min-w-0 flex-col gap-3"
    >
      <h3 className="text-base font-semibold tracking-tight break-words">
        Watchlista powiadomień
      </h3>

      <div className="flex min-w-0 flex-wrap items-center gap-2 text-xs text-muted-foreground">
        <span data-testid="network-watchlist-count">
          {`Aktywnych wpisów: ${items.length} / ${WATCHLIST_LIMIT}`}
        </span>
        <span aria-hidden="true">·</span>
        <span>
          Alerty trafiają do wybranego kanału Watchdoga; filtr pokrycia dotyczy
          kraju (kod ISO2), a awarie pasują do identyfikatorów miasta, IXP i
          ASN.
        </span>
      </div>

      {watchdogsQuery.isPending ? (
        <LoadingState variant="inline" />
      ) : null}
      {watchdogsQuery.isError ? (
        <ErrorState
          message={apiErrorMessage(
            watchdogsQuery.error,
            'Nie udało się pobrać kanałów powiadomień.',
          )}
          onRetry={() => watchdogsQuery.refetch({ throwOnError: true })}
        />
      ) : null}
      {!watchdogsQuery.isPending &&
      !watchdogsQuery.isError &&
      watchdogs.length === 0 ? (
        <NetworkNote
          tone="warning"
          testId="network-watchlist-no-channel-note"
        >
          <span>{WATCHLIST_NO_CHANNEL_MESSAGE} </span>
          <Link
            to="/watchdogs"
            className="pointer-coarse:inline-flex pointer-coarse:min-h-11 pointer-coarse:min-w-11 pointer-coarse:items-center inline-flex min-h-8 items-center font-medium text-primary underline underline-offset-4 outline-none hover:text-primary/80 focus-visible:ring-3 focus-visible:ring-ring/50"
          >
            Przejdź do Watchdogów
          </Link>
        </NetworkNote>
      ) : null}

      <form
        onSubmit={handleSubmit}
        aria-label="Dodaj wpis watchlisty"
        className="flex min-w-0 flex-col gap-3 rounded-lg border border-border bg-card p-3"
        noValidate
      >
        <div className="flex min-w-0 flex-col gap-3 sm:flex-row sm:flex-wrap">
          <Field
            id="network-watchlist-channel"
            label="Kanał powiadomień"
            className="min-w-0 flex-1 basis-full sm:basis-64"
          >
            {({ id, ...controlProps }) => (
              <Select
                value={effectiveWatchdogId}
                onValueChange={(next) => {
                  setSelectedWatchdogId(next)
                  setFormError(null)
                  setStatusMessage(null)
                }}
                disabled={watchdogsQuery.isPending || watchdogs.length === 0}
              >
                <SelectTrigger
                  id={id}
                  {...controlProps}
                  aria-label="Kanał powiadomień"
                  className="w-full min-w-0"
                >
                  <SelectValue placeholder="Wybierz kanał" />
                </SelectTrigger>
                <SelectContent>
                  {watchdogs.map((watchdog) => (
                    <SelectItem key={watchdog.id} value={watchdog.id}>
                      {channelLabel(watchdog)}
                    </SelectItem>
                  ))}
                </SelectContent>
              </Select>
            )}
          </Field>

          <Field
            id="network-watchlist-type"
            label="Typ encji"
            className="min-w-0 flex-1 basis-full sm:basis-40"
          >
            {({ id, ...controlProps }) => (
              <Select
                value={entityType}
                onValueChange={(next) => {
                  setEntityType(next)
                  setFormError(null)
                  setStatusMessage(null)
                }}
              >
                <SelectTrigger
                  id={id}
                  {...controlProps}
                  aria-label="Typ encji watchlisty"
                  className="w-full min-w-0"
                >
                  <SelectValue />
                </SelectTrigger>
                <SelectContent>
                  {WATCHLIST_ENTITY_TYPES.map((type) => (
                    <SelectItem key={type} value={type}>
                      {watchlistEntityTypeLabel(type)}
                    </SelectItem>
                  ))}
                </SelectContent>
              </Select>
            )}
          </Field>

          <Field
            id="network-watchlist-key"
            label="Klucz encji watchlisty"
            hint={watchlistEntityKeyHint(entityType)}
            className="min-w-0 flex-1 basis-full sm:basis-52"
          >
            {({ id, ...controlProps }) => (
              <Input
                id={id}
                {...controlProps}
                value={entityKey}
                placeholder="np. PL, 32, OONI"
                autoComplete="off"
                onChange={(event) => {
                  setEntityKey(event.target.value)
                  setFormError(null)
                }}
              />
            )}
          </Field>

          <Field
            id="network-watchlist-filter"
            label="Filtr zmian"
            className="min-w-0 flex-1 basis-full sm:basis-52"
          >
            {({ id, ...controlProps }) => (
              <Select
                value={changeFilter}
                onValueChange={(next) => {
                  setChangeFilter(next)
                  setFormError(null)
                  setStatusMessage(null)
                }}
              >
                <SelectTrigger
                  id={id}
                  {...controlProps}
                  aria-label="Filtr zmian watchlisty"
                  className="w-full min-w-0"
                >
                  <SelectValue />
                </SelectTrigger>
                <SelectContent>
                  {WATCHLIST_CHANGE_FILTERS.map((filter) => (
                    <SelectItem key={filter} value={filter}>
                      {watchlistFilterLabel(filter)}
                    </SelectItem>
                  ))}
                </SelectContent>
              </Select>
            )}
          </Field>
        </div>

        {coverageUnsupported ? (
          <NetworkNote
            tone="warning"
            testId="network-watchlist-coverage-note"
            role="alert"
          >
            {WATCHLIST_COVERAGE_COUNTRY_MESSAGE}
          </NetworkNote>
        ) : null}
        {formError ? (
          <NetworkNote
            tone="danger"
            testId="network-watchlist-error"
            role="alert"
          >
            {formError}
          </NetworkNote>
        ) : null}
        {statusMessage ? (
          <p
            role="status"
            data-testid="network-watchlist-status"
            className="text-xs text-success break-words"
          >
            {statusMessage}
          </p>
        ) : null}
        {atLimit ? (
          <p className="text-xs text-muted-foreground break-words">
            Osiągnięto limit 50 aktywnych wpisów watchlisty.
          </p>
        ) : null}

        <div className="flex min-w-0 flex-wrap items-center gap-2">
          <Button type="submit" size="sm" disabled={submitDisabled}>
            {createMutation.isPending ? 'Dodawanie…' : 'Dodaj do watchlisty'}
          </Button>
        </div>
      </form>

      <QueryState
        isPending={watchlistQuery.isPending}
        isError={watchlistQuery.isError}
        error={watchlistQuery.error}
        onRetry={() => watchlistQuery.refetch({ throwOnError: true })}
        errorFallback="Nie udało się pobrać watchlisty."
        isEmpty={
          !watchlistQuery.isPending &&
          !watchlistQuery.isError &&
          items.length === 0
        }
        loading={<LoadingState variant="table" />}
        empty={
          <EmptyState
            title="Brak wpisów watchlisty"
            description="Dodaj wpis, aby otrzymywać powiadomienia o zmianach wybranej encji."
          />
        }
      >
        <div className="min-w-0">
          <DataTable
            rows={items}
            columns={columns}
            rowKey={(row) => row.id}
            rowTestId={() => 'network-watchlist-row'}
            ariaLabel="Aktywna watchlista powiadomień"
          />
        </div>
      </QueryState>
    </section>
  )
}
