import { useState } from 'react'
import { Copy } from 'lucide-react'
import { toast } from 'sonner'

import { QueryState } from '@/components/data/query-state'
import { LoadingState } from '@/components/data/loading-state'
import {
  AlertDialog,
  AlertDialogAction,
  AlertDialogCancel,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogTitle,
} from '@/components/ui/alert-dialog'
import { Button } from '@/components/ui/button'
import { apiErrorMessage } from '@/lib/apiErrors'
import { formatDateTime } from '@/lib/format'

import {
  useCreateWatchdogFeedToken,
  useDeleteWatchdogFeedToken,
  useWatchdogFeedToken,
} from './useWatchdogs'

const FEED_ADDRESS_WARNING =
  'Adres zawiera sekret — skopiuj go teraz; po zamknięciu nie będzie pokazany ponownie.'

/**
 * Rotating per-user Atom alert feed card.
 *
 * The GET status never contains the raw token. A freshly created or rotated
 * token is shown once as a full readonly URL and kept only in local component
 * state; it is not written to the query cache or storage, so a reload shows
 * only the creation and last-use metadata.
 */
export function WatchdogFeedCard() {
  const statusQuery = useWatchdogFeedToken()
  const createToken = useCreateWatchdogFeedToken()
  const deleteToken = useDeleteWatchdogFeedToken()
  const [newFeedPath, setNewFeedPath] = useState<string | null>(null)
  const [createError, setCreateError] = useState<string | null>(null)
  const [dialogError, setDialogError] = useState<string | null>(null)
  const [rotateOpen, setRotateOpen] = useState(false)
  const [revokeOpen, setRevokeOpen] = useState(false)

  const status = statusQuery.data
  const fullFeedUrl =
    newFeedPath === null ? null : `${window.location.origin}${newFeedPath}`

  async function handleGenerate() {
    setCreateError(null)
    setDialogError(null)

    try {
      const created = await createToken.mutateAsync()
      setNewFeedPath(created.feed_path)
      toast.success('Wygenerowano adres Atom.')
    } catch (error) {
      setCreateError(
        apiErrorMessage(error, 'Nie udało się wygenerować adresu Atom.'),
      )
    }
  }

  async function confirmRotate() {
    setDialogError(null)

    try {
      const created = await createToken.mutateAsync()
      setNewFeedPath(created.feed_path)
      setRotateOpen(false)
      toast.success('Wygenerowano nowy adres Atom.')
    } catch (error) {
      setDialogError(
        apiErrorMessage(error, 'Nie udało się obrócić adresu Atom.'),
      )
    }
  }

  async function confirmRevoke() {
    setDialogError(null)

    try {
      await deleteToken.mutateAsync()
      setNewFeedPath(null)
      setRevokeOpen(false)
      toast.success('Adres Atom został odwołany.')
    } catch (error) {
      setDialogError(
        apiErrorMessage(error, 'Nie udało się odwołać adresu Atom.'),
      )
    }
  }

  async function copyAddress() {
    if (fullFeedUrl === null) {
      return
    }

    try {
      if (!navigator.clipboard?.writeText) {
        throw new Error('clipboard unavailable')
      }
      await navigator.clipboard.writeText(fullFeedUrl)
      toast.success('Skopiowano adres Atom.')
    } catch {
      toast.error('Nie udało się skopiować adresu Atom.')
    }
  }

  return (
    <section
      data-testid="watchdog-feed-card"
      aria-labelledby="watchdog-feed-title"
      className="flex min-w-0 flex-col gap-3 rounded-xl border border-border bg-card p-4"
    >
      <div className="flex min-w-0 flex-col gap-1">
        <h2 id="watchdog-feed-title" className="text-base font-semibold">
          Kanał Atom (RSS/Atom)
        </h2>
        <p className="text-sm break-words text-muted-foreground">
          Otrzymuj alerty watchdoga w czytniku RSS/Atom. Kanał pokazuje do 50
          ostatnich alertów i nie wymaga logowania — adres jest sekretem.
        </p>
      </div>

      <QueryState
        isPending={statusQuery.isPending}
        isError={statusQuery.isError}
        error={statusQuery.error}
        onRetry={() => statusQuery.refetch({ throwOnError: true })}
        errorFallback="Nie udało się pobrać stanu kanału Atom."
        loading={<LoadingState variant="inline" />}
      >
        {status?.enabled ? (
          <div className="flex min-w-0 flex-col gap-3">
            <dl className="grid gap-1 text-sm sm:grid-cols-2">
              <div className="flex flex-wrap gap-1">
                <dt className="text-muted-foreground">Utworzono:</dt>
                <dd>{formatDateTime(status.created_at)}</dd>
              </div>
              <div className="flex flex-wrap gap-1">
                <dt className="text-muted-foreground">Ostatnio użyto:</dt>
                <dd>
                  {status.last_used_at
                    ? formatDateTime(status.last_used_at)
                    : 'Jeszcze nie użyto'}
                </dd>
              </div>
            </dl>
            <div className="flex flex-wrap gap-2">
              <Button
                type="button"
                variant="outline"
                size="sm"
                disabled={createToken.isPending}
                onClick={() => {
                  setDialogError(null)
                  setRotateOpen(true)
                }}
              >
                Obróć adres
              </Button>
              <Button
                type="button"
                variant="destructive"
                size="sm"
                disabled={deleteToken.isPending}
                onClick={() => {
                  setDialogError(null)
                  setRevokeOpen(true)
                }}
              >
                Odwołaj
              </Button>
            </div>
          </div>
        ) : (
          <div className="flex flex-col items-start gap-3">
            <p className="text-sm break-words text-muted-foreground">
              Brak aktywnego adresu Atom. Wygeneruj adres, aby dodać kanał do
              czytnika.
            </p>
            <Button
              type="button"
              size="sm"
              disabled={createToken.isPending}
              onClick={() => void handleGenerate()}
            >
              Wygeneruj adres Atom
            </Button>
            {createError ? (
              <p
                role="alert"
                className="rounded-lg border border-destructive/40 p-2 text-sm break-words text-destructive"
              >
                {createError}
              </p>
            ) : null}
          </div>
        )}
      </QueryState>

      {fullFeedUrl ? (
        <div className="flex min-w-0 flex-col gap-2 rounded-lg border border-border bg-muted/40 p-3">
          <label htmlFor="watchdog-feed-url" className="text-sm font-medium">
            Adres kanału Atom
          </label>
          <div className="flex min-w-0 flex-col gap-2 sm:flex-row">
            <input
              id="watchdog-feed-url"
              data-testid="watchdog-feed-url"
              type="text"
              readOnly
              value={fullFeedUrl}
              onFocus={(event) => event.currentTarget.select()}
              className="min-w-0 flex-1 rounded-lg border border-input bg-background px-3 py-2 font-mono text-xs outline-none focus-visible:border-ring focus-visible:ring-3 focus-visible:ring-ring/50"
            />
            <Button
              type="button"
              variant="outline"
              size="sm"
              onClick={() => void copyAddress()}
            >
              <Copy aria-hidden="true" />
              Kopiuj
            </Button>
          </div>
          <p role="note" className="text-xs break-words text-destructive">
            {FEED_ADDRESS_WARNING}
          </p>
        </div>
      ) : null}

      <AlertDialog
        open={rotateOpen}
        onOpenChange={(open) => {
          setRotateOpen(open)
          if (!open) {
            setDialogError(null)
          }
        }}
      >
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>Obróć adres Atom</AlertDialogTitle>
            <AlertDialogDescription>
              Dotychczasowy adres przestanie działać natychmiast. Nowy adres
              będzie pokazany tylko po tej operacji — skopiuj go od razu.
            </AlertDialogDescription>
          </AlertDialogHeader>

          {dialogError ? (
            <p
              role="alert"
              className="rounded-lg border border-destructive/40 p-2 text-sm break-words text-destructive"
            >
              {dialogError}
            </p>
          ) : null}

          <AlertDialogFooter>
            <AlertDialogCancel
              disabled={createToken.isPending}
              onClick={() => {
                setRotateOpen(false)
                setDialogError(null)
              }}
            >
              Anuluj
            </AlertDialogCancel>
            <AlertDialogAction
              disabled={createToken.isPending}
              onClick={(event) => {
                event.preventDefault()
                void confirmRotate()
              }}
            >
              Obróć adres
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>

      <AlertDialog
        open={revokeOpen}
        onOpenChange={(open) => {
          setRevokeOpen(open)
          if (!open) {
            setDialogError(null)
          }
        }}
      >
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>Odwołaj adres Atom</AlertDialogTitle>
            <AlertDialogDescription>
              Kanał Atom przestanie działać, a czytnik nie będzie już
              otrzymywał alertów. Czy na pewno odwołać adres?
            </AlertDialogDescription>
          </AlertDialogHeader>

          {dialogError ? (
            <p
              role="alert"
              className="rounded-lg border border-destructive/40 p-2 text-sm break-words text-destructive"
            >
              {dialogError}
            </p>
          ) : null}

          <AlertDialogFooter>
            <AlertDialogCancel
              disabled={deleteToken.isPending}
              onClick={() => {
                setRevokeOpen(false)
                setDialogError(null)
              }}
            >
              Anuluj
            </AlertDialogCancel>
            <AlertDialogAction
              variant="destructive"
              disabled={deleteToken.isPending}
              onClick={(event) => {
                event.preventDefault()
                void confirmRevoke()
              }}
            >
              Odwołaj
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </section>
  )
}
