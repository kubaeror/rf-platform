import { useState } from 'react'
import { Ellipsis } from 'lucide-react'
import { toast } from 'sonner'

import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from '@/components/ui/dialog'
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu'
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from '@/components/ui/table'
import { useAuth } from '@/features/auth/useAuth'
import {
  EMPTY_VALUE,
  formatDateTime,
  formatFrequencyHz,
  formatKm,
} from '@/lib/format'
import type { WatchdogSummary } from '@/types/api'

import { WatchdogDialog } from './WatchdogDialog'
import { WatchdogEvents } from './WatchdogEvents'
import {
  DEFAULT_RADIUS_METERS,
  useDeleteWatchdog,
  useTestWatchdog,
  useWatchdogs,
  watchdogChannelLabel,
  watchdogErrorMessage,
  watchdogEventLabel,
} from './useWatchdogs'

const COORDINATE_FORMAT = new Intl.NumberFormat('pl-PL', {
  minimumFractionDigits: 3,
  maximumFractionDigits: 5,
})

function frequencySummary(watchdog: WatchdogSummary): string {
  const min = watchdog.freq_min_hz
  const max = watchdog.freq_max_hz

  if (min !== null && max !== null) {
    return `${formatFrequencyHz(min)} – ${formatFrequencyHz(max)}`
  }
  if (min !== null) {
    return `od ${formatFrequencyHz(min)}`
  }

  return `do ${formatFrequencyHz(max)}`
}

export function watchdogFilterSummary(watchdog: WatchdogSummary): string {
  const parts: string[] = []

  if (watchdog.center) {
    const radius = watchdog.radius_meters ?? DEFAULT_RADIUS_METERS
    parts.push(
      `Obszar ${COORDINATE_FORMAT.format(watchdog.center.lat)}, ` +
        `${COORDINATE_FORMAT.format(watchdog.center.lon)} · ` +
        formatKm(radius / 1000),
    )
  }

  if (watchdog.teryt_code) {
    parts.push(`TERYT ${watchdog.teryt_code}`)
  }

  if (watchdog.freq_min_hz !== null || watchdog.freq_max_hz !== null) {
    parts.push(frequencySummary(watchdog))
  }

  return parts.join(' · ') || EMPTY_VALUE
}

function WatchdogTable({
  watchdogs,
  showOwner,
  onEdit,
  onTest,
  onDelete,
}: {
  watchdogs: WatchdogSummary[]
  showOwner: boolean
  onEdit: (watchdog: WatchdogSummary) => void
  onTest: (watchdog: WatchdogSummary) => void
  onDelete: (watchdog: WatchdogSummary) => void
}) {
  return (
    <Table data-testid="watchdogs-table" aria-label="Watchdogi">
      <TableHeader>
        <TableRow>
          <TableHead>Nazwa</TableHead>
          {showOwner ? <TableHead>Właściciel</TableHead> : null}
          <TableHead>Kanał</TableHead>
          <TableHead>Cel</TableHead>
          <TableHead>Filtry</TableHead>
          <TableHead>Typy zdarzeń</TableHead>
          <TableHead>Aktywny</TableHead>
          <TableHead>Ostatni alert</TableHead>
          <TableHead className="text-right">Akcje</TableHead>
        </TableRow>
      </TableHeader>
      <TableBody>
        {watchdogs.map((watchdog) => (
          <TableRow key={watchdog.id} data-testid="watchdog-row">
            <TableCell className="font-medium">{watchdog.name}</TableCell>
            {showOwner ? (
              <TableCell className="text-muted-foreground">
                {/* The API masks targets for non-owners, so this flag is the
                    only owner signal exposed in WatchdogSummary. */}
                {watchdog.target_masked ? 'Inny użytkownik' : 'Ty'}
              </TableCell>
            ) : null}
            <TableCell>
              <Badge variant="outline">
                {watchdogChannelLabel(watchdog.channel_type)}
              </Badge>
            </TableCell>
            <TableCell className="text-muted-foreground">
              <span data-testid="watchdog-target">
                {watchdog.target_masked ? 'Ukryty' : 'Widoczny'}
              </span>
            </TableCell>
            <TableCell className="max-w-72 whitespace-normal">
              {watchdogFilterSummary(watchdog)}
            </TableCell>
            <TableCell className="max-w-72 whitespace-normal">
              {watchdog.event_types.length > 0 ? (
                <div className="flex flex-wrap gap-1">
                  {watchdog.event_types.map((eventType) => (
                    <Badge key={eventType} variant="outline">
                      {watchdogEventLabel(eventType)}
                    </Badge>
                  ))}
                </div>
              ) : (
                EMPTY_VALUE
              )}
            </TableCell>
            <TableCell>
              <Badge variant={watchdog.is_active ? 'secondary' : 'outline'}>
                {watchdog.is_active ? 'Aktywny' : 'Nieaktywny'}
              </Badge>
            </TableCell>
            <TableCell className="text-muted-foreground">
              {formatDateTime(watchdog.last_fired_at)}
            </TableCell>
            <TableCell className="text-right">
              <DropdownMenu>
                <DropdownMenuTrigger asChild>
                  <Button
                    type="button"
                    variant="ghost"
                    size="icon-sm"
                    aria-label={`Akcje dla ${watchdog.name}`}
                  >
                    <Ellipsis aria-hidden="true" />
                  </Button>
                </DropdownMenuTrigger>
                <DropdownMenuContent align="end">
                  <DropdownMenuItem onSelect={() => onEdit(watchdog)}>
                    Edytuj
                  </DropdownMenuItem>
                  <DropdownMenuItem onSelect={() => onTest(watchdog)}>
                    Testuj
                  </DropdownMenuItem>
                  <DropdownMenuSeparator />
                  <DropdownMenuItem
                    variant="destructive"
                    onSelect={() => onDelete(watchdog)}
                  >
                    Usuń
                  </DropdownMenuItem>
                </DropdownMenuContent>
              </DropdownMenu>
            </TableCell>
          </TableRow>
        ))}
      </TableBody>
    </Table>
  )
}

export function WatchdogsPage() {
  const { user } = useAuth()
  const isAdmin = user?.role === 'admin'
  const [showAll, setShowAll] = useState(false)
  const { data, isPending, isError, refetch } = useWatchdogs(
    isAdmin && showAll,
  )
  const deleteWatchdog = useDeleteWatchdog()
  const testWatchdog = useTestWatchdog()

  const watchdogs = data?.items ?? []

  const [dialogOpen, setDialogOpen] = useState(false)
  const [editing, setEditing] = useState<WatchdogSummary | null>(null)
  const [deleteTarget, setDeleteTarget] = useState<WatchdogSummary | null>(
    null,
  )
  const [deleteError, setDeleteError] = useState<string | null>(null)
  const [notice, setNotice] = useState<string | null>(null)
  const [actionError, setActionError] = useState<string | null>(null)

  function openCreate() {
    setEditing(null)
    setDialogOpen(true)
  }

  function openEdit(watchdog: WatchdogSummary) {
    setEditing(watchdog)
    setDialogOpen(true)
  }

  async function testAlert(watchdog: WatchdogSummary) {
    setNotice(null)
    setActionError(null)

    try {
      await testWatchdog.mutateAsync(watchdog.id)
      setNotice('Testowy alert zakolejkowany.')
      toast.success('Testowy alert zakolejkowany.')
    } catch (error) {
      setActionError(
        watchdogErrorMessage(
          error,
          'Nie udało się zakolejkować testowego alertu.',
        ),
      )
    }
  }

  async function confirmDelete() {
    if (!deleteTarget) {
      return
    }

    setDeleteError(null)

    try {
      await deleteWatchdog.mutateAsync(deleteTarget.id)
      toast.success('Watchdog został usunięty.')
      setDeleteTarget(null)
    } catch {
      setDeleteError('Nie udało się usunąć watchdoga.')
    }
  }

  return (
    <section
      data-testid="watchdogs-page"
      aria-labelledby="watchdogs-title"
      className="flex h-full flex-col gap-4 overflow-y-auto p-6"
    >
      <div className="flex flex-wrap items-start justify-between gap-3">
        <div className="flex flex-col gap-1">
          <h2 id="watchdogs-title" className="text-lg font-semibold">
            Watchdogi
          </h2>
          <p className="text-sm text-muted-foreground">
            Otrzymuj alerty Discord lub Telegram o zmianach stacji, kanałów i
            przemienników.
          </p>
          {isAdmin ? (
            <label className="mt-1 flex items-center gap-2 text-sm text-muted-foreground">
              <input
                type="checkbox"
                className="size-4 rounded border-input accent-primary"
                checked={showAll}
                onChange={(event) => setShowAll(event.target.checked)}
              />
              Pokaż watchdogi wszystkich użytkowników
            </label>
          ) : null}
        </div>
        <Button type="button" onClick={openCreate}>
          Nowy watchdog
        </Button>
      </div>

      {notice ? (
        <p
          role="status"
          aria-live="polite"
          className="rounded-lg border border-border bg-muted/40 p-2 text-sm"
        >
          {notice}
        </p>
      ) : null}

      {actionError ? (
        <p
          role="alert"
          className="rounded-lg border border-destructive/40 p-2 text-sm text-destructive"
        >
          {actionError}
        </p>
      ) : null}

      {isError ? (
        <div
          role="alert"
          className="rounded-lg border border-destructive/40 p-3 text-sm text-destructive"
        >
          <p>Nie udało się pobrać listy watchdogów.</p>
          <button
            type="button"
            className="mt-2 min-h-8 underline underline-offset-4"
            onClick={() => void refetch()}
          >
            Spróbuj ponownie
          </button>
        </div>
      ) : null}

      {isPending ? (
        <p role="status" className="text-sm text-muted-foreground">
          Ładowanie watchdogów…
        </p>
      ) : null}

      {!isPending && !isError && watchdogs.length === 0 ? (
        <p role="status" className="text-sm text-muted-foreground">
          Brak watchdogów. Dodaj pierwszy, aby otrzymywać alerty.
        </p>
      ) : null}

      {!isError && watchdogs.length > 0 ? (
        <div className="rounded-lg border border-border">
          <WatchdogTable
            watchdogs={watchdogs}
            showOwner={isAdmin && showAll}
            onEdit={openEdit}
            onTest={(watchdog) => void testAlert(watchdog)}
            onDelete={(watchdog) => {
              setDeleteError(null)
              setDeleteTarget(watchdog)
            }}
          />
        </div>
      ) : null}

      <WatchdogEvents />

      <WatchdogDialog
        open={dialogOpen}
        watchdog={editing}
        onOpenChange={(open) => {
          setDialogOpen(open)
          if (!open) {
            setEditing(null)
          }
        }}
      />

      <Dialog
        open={deleteTarget !== null}
        onOpenChange={(open) => {
          if (!open) {
            setDeleteTarget(null)
            setDeleteError(null)
          }
        }}
      >
        <DialogContent>
          <DialogHeader>
            <DialogTitle>Usuń watchdoga</DialogTitle>
            <DialogDescription>
              {deleteTarget
                ? `Czy na pewno usunąć watchdoga ${deleteTarget.name}? Tej operacji nie można cofnąć.`
                : 'Tej operacji nie można cofnąć.'}
            </DialogDescription>
          </DialogHeader>

          {deleteError ? (
            <p
              role="alert"
              className="rounded-lg border border-destructive/40 p-2 text-sm text-destructive"
            >
              {deleteError}
            </p>
          ) : null}

          <DialogFooter>
            <Button
              type="button"
              variant="outline"
              onClick={() => setDeleteTarget(null)}
            >
              Anuluj
            </Button>
            <Button
              type="button"
              variant="destructive"
              disabled={deleteWatchdog.isPending}
              onClick={() => void confirmDelete()}
            >
              Usuń watchdoga
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>
    </section>
  )
}
