import { useState } from 'react'
import { Ellipsis } from 'lucide-react'
import { toast } from 'sonner'

import {
  DataTable,
  type DataTableColumn,
} from '@/components/data/data-table'
import { EmptyState } from '@/components/data/empty-state'
import { FilterBar } from '@/components/data/filter-bar'
import { LoadingState } from '@/components/data/loading-state'
import { QueryState } from '@/components/data/query-state'
import { StatusBadge } from '@/components/data/status-badge'
import { PageHeader } from '@/components/layout/page-header'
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
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Checkbox } from '@/components/ui/checkbox'
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu'
import { useAuth } from '@/features/auth/useAuth'
import { apiErrorMessage } from '@/lib/apiErrors'
import {
  EMPTY_VALUE,
  formatDateTime,
  formatFrequencyHz,
  formatKm,
} from '@/lib/format'
import { labelOf } from '@/lib/labels'
import type { WatchdogSummary } from '@/types/api'

import { WatchdogDialog } from './WatchdogDialog'
import { WatchdogEvents } from './WatchdogEvents'
import {
  DEFAULT_RADIUS_METERS,
  useDeleteWatchdog,
  useTestWatchdog,
  useWatchdogs,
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
  const columns: DataTableColumn<WatchdogSummary>[] = [
    {
      id: 'name',
      header: 'Nazwa',
      mobile: 'title',
      cell: (watchdog) => (
        <span className="font-medium break-words">{watchdog.name}</span>
      ),
    },
    ...(showOwner
      ? [
          {
            id: 'owner',
            header: 'Właściciel',
            mobile: 'meta' as const,
            cell: (watchdog: WatchdogSummary) => (
              <span className="text-muted-foreground">
                {/* The API masks targets for non-owners, so this flag is the
                    only owner signal exposed in WatchdogSummary. */}
                {watchdog.target_masked ? 'Inny użytkownik' : 'Ty'}
              </span>
            ),
          },
        ]
      : []),
    {
      id: 'channel',
      header: 'Kanał',
      mobile: 'meta',
      cell: (watchdog) => (
        <Badge variant="outline">
          {labelOf('watchdogChannel', watchdog.channel_type)}
        </Badge>
      ),
    },
    {
      id: 'target',
      header: 'Cel',
      mobile: 'meta',
      cell: (watchdog) => (
        <span data-testid="watchdog-target" className="text-muted-foreground">
          {watchdog.target_masked ? 'Ukryty' : 'Widoczny'}
        </span>
      ),
    },
    {
      id: 'filters',
      header: 'Filtry',
      mobile: 'body',
      cell: (watchdog) => (
        <span className="break-words">{watchdogFilterSummary(watchdog)}</span>
      ),
    },
    {
      id: 'eventTypes',
      header: 'Typy zdarzeń',
      mobile: 'body',
      cell: (watchdog) =>
        watchdog.event_types.length > 0 ? (
          <div className="flex flex-wrap gap-1">
            {watchdog.event_types.map((eventType) => (
              <Badge key={eventType} variant="outline">
                {labelOf('watchdogEvent', eventType)}
              </Badge>
            ))}
          </div>
        ) : (
          EMPTY_VALUE
        ),
    },
    {
      id: 'active',
      header: 'Aktywny',
      mobile: 'meta',
      cell: (watchdog) => (
        <StatusBadge tone={watchdog.is_active ? 'success' : 'neutral'}>
          {watchdog.is_active ? 'Aktywny' : 'Nieaktywny'}
        </StatusBadge>
      ),
    },
    {
      id: 'lastFired',
      header: 'Ostatni alert',
      mobile: 'body',
      cell: (watchdog) => (
        <span className="text-muted-foreground">
          {formatDateTime(watchdog.last_fired_at)}
        </span>
      ),
    },
    {
      id: 'actions',
      header: 'Akcje',
      align: 'right',
      mobile: 'actions',
      cell: (watchdog) => (
        <DropdownMenu>
          <DropdownMenuTrigger asChild>
            <Button
              type="button"
              variant="ghost"
              size="icon-sm"
              className="pointer-coarse:min-h-11 pointer-coarse:min-w-11"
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
      ),
    },
  ]

  return (
    <DataTable
      rows={watchdogs}
      columns={columns}
      rowKey={(watchdog) => watchdog.id}
      rowTestId={() => 'watchdog-row'}
      ariaLabel="Watchdogi"
    />
  )
}

export function WatchdogsPage() {
  const { user } = useAuth()
  const isAdmin = user?.role === 'admin'
  const [showAll, setShowAll] = useState(false)
  const { data, isPending, isError, error, refetch } = useWatchdogs(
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
  const [actionError, setActionError] = useState<string | null>(null)

  function openCreate() {
    setActionError(null)
    setEditing(null)
    setDialogOpen(true)
  }

  function openEdit(watchdog: WatchdogSummary) {
    setActionError(null)
    setEditing(watchdog)
    setDialogOpen(true)
  }

  async function testAlert(watchdog: WatchdogSummary) {
    setActionError(null)

    try {
      await testWatchdog.mutateAsync(watchdog.id)
      toast.success('Testowy alert zakolejkowany.')
    } catch (error) {
      setActionError(
        apiErrorMessage(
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
    setActionError(null)

    try {
      await deleteWatchdog.mutateAsync(deleteTarget.id)
      toast.success('Watchdog został usunięty.')
      setDeleteTarget(null)
    } catch (error) {
      setDeleteError(
        apiErrorMessage(error, 'Nie udało się usunąć watchdoga.'),
      )
    }
  }

  return (
    <section
      data-testid="watchdogs-page"
      aria-label="Watchdogi"
      className="@container flex min-w-0 flex-col gap-4"
    >
      <PageHeader
        title="Watchdogi"
        description="Otrzymuj alerty Discord lub Telegram o zmianach stacji, kanałów i przemienników."
        actions={
          <Button type="button" onClick={openCreate}>
            Nowy watchdog
          </Button>
        }
      />

      {isAdmin ? (
        <FilterBar>
          <Checkbox
            id="watchdogs-show-all"
            label="Pokaż watchdogi wszystkich użytkowników"
            description="Lista obejmie watchdogi wszystkich użytkowników. Alerty poniżej nadal dotyczą tylko Twoich watchdogów."
            checked={showAll}
            onCheckedChange={(checked) => {
              setActionError(null)
              setShowAll(checked)
            }}
          />
        </FilterBar>
      ) : null}

      {actionError ? (
        <p
          role="alert"
          className="rounded-lg border border-destructive/40 p-2 text-sm break-words text-destructive"
        >
          {actionError}
        </p>
      ) : null}

      <QueryState
        isPending={isPending}
        isError={isError}
        error={error}
        onRetry={() => void refetch()}
        errorFallback="Nie udało się pobrać listy watchdogów."
        isEmpty={watchdogs.length === 0}
        loading={<LoadingState variant="table" />}
        empty={
          <EmptyState title="Brak watchdogów. Dodaj pierwszy, aby otrzymywać alerty." />
        }
      >
        <div data-testid="watchdogs-table" className="min-w-0">
          <WatchdogTable
            watchdogs={watchdogs}
            showOwner={isAdmin && showAll}
            onEdit={openEdit}
            onTest={(watchdog) => void testAlert(watchdog)}
            onDelete={(watchdog) => {
              setActionError(null)
              setDeleteError(null)
              setDeleteTarget(watchdog)
            }}
          />
        </div>
      </QueryState>

      <WatchdogEvents showAllUsers={isAdmin && showAll} />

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

      <AlertDialog
        open={deleteTarget !== null}
        onOpenChange={(open) => {
          if (!open) {
            setDeleteTarget(null)
            setDeleteError(null)
          }
        }}
      >
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>Usuń watchdoga</AlertDialogTitle>
            <AlertDialogDescription>
              {deleteTarget
                ? `Czy na pewno usunąć watchdoga ${deleteTarget.name}? Tej operacji nie można cofnąć.`
                : 'Tej operacji nie można cofnąć.'}
            </AlertDialogDescription>
          </AlertDialogHeader>

          {deleteError ? (
            <p
              role="alert"
              className="rounded-lg border border-destructive/40 p-2 text-sm break-words text-destructive"
            >
              {deleteError}
            </p>
          ) : null}

          <AlertDialogFooter>
            <AlertDialogCancel
              disabled={deleteWatchdog.isPending}
              onClick={() => {
                setDeleteTarget(null)
                setDeleteError(null)
              }}
            >
              Anuluj
            </AlertDialogCancel>
            <AlertDialogAction
              variant="destructive"
              disabled={deleteWatchdog.isPending}
              onClick={(event) => {
                event.preventDefault()
                void confirmDelete()
              }}
            >
              Usuń watchdoga
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </section>
  )
}
