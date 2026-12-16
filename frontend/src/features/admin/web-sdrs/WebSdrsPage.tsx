import { useState } from 'react'
import { Ellipsis } from 'lucide-react'
import { toast } from 'sonner'

import {
  DataTable,
  type DataTableColumn,
} from '@/components/data/data-table'
import { EmptyState } from '@/components/data/empty-state'
import { ErrorState } from '@/components/data/error-state'
import { LoadingState } from '@/components/data/loading-state'
import { QueryState } from '@/components/data/query-state'
import { StatusBadge, type StatusTone } from '@/components/data/status-badge'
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
import { Button } from '@/components/ui/button'
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu'
import { apiErrorMessage } from '@/lib/apiErrors'
import { EMPTY_VALUE, formatDateTime } from '@/lib/format'
import { isKnownLabel, labelOf } from '@/lib/labels'
import type { AdminWebSdrSummary } from '@/types/api'

import { RawCode } from '../adminLabels'
import { WebSdrDialog } from './WebSdrDialog'
import { useDeleteWebSdr, useUpdateWebSdr, useWebSdrs } from './useWebSdrs'

function statusTone(status: string): StatusTone {
  if (status === 'ONLINE') {
    return 'success'
  }

  if (status === 'OFFLINE') {
    return 'danger'
  }

  return 'neutral'
}

function safeHttpUrl(value: string): string | null {
  try {
    const url = new URL(value)
    return url.protocol === 'http:' || url.protocol === 'https:'
      ? url.toString()
      : null
  } catch {
    return null
  }
}

function locationLabel(receiver: AdminWebSdrSummary): string {
  if (receiver.location_name) {
    return receiver.location_name
  }

  if (receiver.location) {
    return `${receiver.location.lat.toFixed(4)}, ${receiver.location.lon.toFixed(4)}`
  }

  return EMPTY_VALUE
}

function ReceiverTable({
  receivers,
  onEdit,
  onToggleActive,
  onDelete,
}: {
  receivers: AdminWebSdrSummary[]
  onEdit: (receiver: AdminWebSdrSummary) => void
  onToggleActive: (receiver: AdminWebSdrSummary) => void
  onDelete: (receiver: AdminWebSdrSummary) => void
}) {
  const columns: DataTableColumn<AdminWebSdrSummary>[] = [
    {
      id: 'name',
      header: 'Nazwa',
      mobile: 'title',
      cell: (receiver) => (
        <span className="font-medium break-words">{receiver.name}</span>
      ),
    },
    {
      id: 'url',
      header: 'URL',
      mobile: 'body',
      cell: (receiver) => {
        const href = safeHttpUrl(receiver.url)
        return href ? (
          <a
            href={href}
            target="_blank"
            rel="noopener noreferrer"
            className="break-all underline underline-offset-4"
          >
            {receiver.url}
          </a>
        ) : (
          <span className="break-all">{receiver.url}</span>
        )
      },
    },
    {
      id: 'location',
      header: 'Lokalizacja',
      mobile: 'meta',
      cell: (receiver) => (
        <span className="text-muted-foreground">{locationLabel(receiver)}</span>
      ),
    },
    {
      id: 'bands',
      header: 'Pasma',
      mobile: 'meta',
      cell: (receiver) => (
        <span className="text-muted-foreground">
          {receiver.bands ?? EMPTY_VALUE}
        </span>
      ),
    },
    {
      id: 'status',
      header: 'Status',
      mobile: 'meta',
      cell: (receiver) => (
        <span className="inline-flex min-w-0 flex-wrap items-center gap-1">
          <StatusBadge tone={statusTone(receiver.status)}>
            {labelOf('liveStatus', receiver.status)}
          </StatusBadge>
          {!isKnownLabel('liveStatus', receiver.status) ? (
            <RawCode>{receiver.status}</RawCode>
          ) : null}
        </span>
      ),
    },
    {
      id: 'lastChecked',
      header: 'Ostatnie sprawdzenie',
      mobile: 'body',
      cell: (receiver) => (
        <span className="text-muted-foreground">
          {formatDateTime(receiver.last_checked_at)}
        </span>
      ),
    },
    {
      id: 'active',
      header: 'Aktywny',
      mobile: 'meta',
      cell: (receiver) => (
        <StatusBadge tone={receiver.is_active ? 'success' : 'neutral'}>
          {receiver.is_active ? 'Aktywny' : 'Nieaktywny'}
        </StatusBadge>
      ),
    },
    {
      id: 'actions',
      header: 'Akcje',
      align: 'right',
      mobile: 'actions',
      cell: (receiver) => (
        <DropdownMenu>
          <DropdownMenuTrigger asChild>
            <Button
              type="button"
              variant="ghost"
              size="icon-sm"
              className="pointer-coarse:min-h-11 pointer-coarse:min-w-11"
              aria-label={`Akcje dla ${receiver.name}`}
            >
              <Ellipsis aria-hidden="true" />
            </Button>
          </DropdownMenuTrigger>
          <DropdownMenuContent align="end">
            <DropdownMenuItem onSelect={() => onEdit(receiver)}>
              Edytuj
            </DropdownMenuItem>
            <DropdownMenuItem onSelect={() => onToggleActive(receiver)}>
              {receiver.is_active ? 'Dezaktywuj' : 'Aktywuj'}
            </DropdownMenuItem>
            <DropdownMenuSeparator />
            <DropdownMenuItem
              variant="destructive"
              onSelect={() => onDelete(receiver)}
            >
              Usuń
            </DropdownMenuItem>
          </DropdownMenuContent>
        </DropdownMenu>
      ),
    },
  ]

  return (
    <div data-testid="web-sdrs-table" className="min-w-0">
      <DataTable
        rows={receivers}
        columns={columns}
        rowKey={(receiver) => receiver.id}
        rowTestId={() => 'web-sdr-row'}
        rowAttributes={(receiver) => ({ 'data-web-sdr': receiver.id })}
        ariaLabel="Odbiorniki WebSDR"
      />
    </div>
  )
}

export function WebSdrsPage() {
  const { data, isPending, isError, error, refetch } = useWebSdrs()
  const updateReceiver = useUpdateWebSdr()
  const deleteReceiver = useDeleteWebSdr()

  const receivers = data?.receivers ?? []
  const [dialogOpen, setDialogOpen] = useState(false)
  const [editing, setEditing] = useState<AdminWebSdrSummary | null>(null)
  const [deleteTarget, setDeleteTarget] = useState<AdminWebSdrSummary | null>(
    null,
  )
  const [deleteError, setDeleteError] = useState<string | null>(null)

  function openCreate() {
    setEditing(null)
    setDialogOpen(true)
  }

  function openEdit(receiver: AdminWebSdrSummary) {
    setEditing(receiver)
    setDialogOpen(true)
  }

  async function toggleActive(receiver: AdminWebSdrSummary) {
    try {
      await updateReceiver.mutateAsync({
        id: receiver.id,
        input: { is_active: !receiver.is_active },
      })
      toast.success(
        receiver.is_active
          ? 'Odbiornik został dezaktywowany.'
          : 'Odbiornik został aktywowany.',
      )
    } catch (caught) {
      toast.error(
        apiErrorMessage(
          caught,
          'Nie udało się zmienić aktywności odbiornika.',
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
      await deleteReceiver.mutateAsync(deleteTarget.id)
      toast.success('Odbiornik został usunięty.')
      setDeleteTarget(null)
    } catch (caught) {
      setDeleteError(
        apiErrorMessage(caught, 'Nie udało się usunąć odbiornika.'),
      )
    }
  }

  const queryPending = isPending && !data
  const queryError = isError && receivers.length === 0
  const queryEmpty = !isPending && !isError && receivers.length === 0

  return (
    <section
      data-testid="admin-web-sdrs-page"
      aria-label="WebSDR"
      className="@container flex min-w-0 flex-col gap-4"
    >
      <PageHeader
        title="WebSDR"
        description="Zarządzaj kuratorowaną listą odbiorników WebSDR. Odbiorniki są sprawdzane co 5 minut."
        actions={
          <Button type="button" onClick={openCreate}>
            Nowy odbiornik
          </Button>
        }
      />

      <QueryState
        isPending={queryPending}
        isError={queryError}
        error={error}
        onRetry={() => refetch({ throwOnError: true })}
        errorFallback="Nie udało się pobrać listy odbiorników WebSDR."
        isEmpty={queryEmpty}
        loading={<LoadingState variant="table" />}
        empty={
          <EmptyState title="Brak skonfigurowanych odbiorników WebSDR." />
        }
      >
        <div className="flex min-w-0 flex-col gap-3">
          {isError ? (
            <ErrorState
              message="Nie udało się odświeżyć listy odbiorników WebSDR. Pokazuję ostatnie znane dane."
              onRetry={() => refetch({ throwOnError: true })}
            />
          ) : null}

          {receivers.length > 0 ? (
            <ReceiverTable
              receivers={receivers}
              onEdit={openEdit}
              onToggleActive={(receiver) => void toggleActive(receiver)}
              onDelete={(receiver) => {
                setDeleteError(null)
                setDeleteTarget(receiver)
              }}
            />
          ) : null}
        </div>
      </QueryState>

      <WebSdrDialog
        open={dialogOpen}
        receiver={editing}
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
        <AlertDialogContent data-testid="web-sdr-delete-confirm">
          <AlertDialogHeader>
            <AlertDialogTitle>Usuń odbiornik WebSDR</AlertDialogTitle>
            <AlertDialogDescription>
              {deleteTarget
                ? `Czy na pewno usunąć odbiornik ${deleteTarget.name}? Tej operacji nie można cofnąć.`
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
              disabled={deleteReceiver.isPending}
              onClick={() => {
                setDeleteTarget(null)
                setDeleteError(null)
              }}
            >
              Anuluj
            </AlertDialogCancel>
            <AlertDialogAction
              variant="destructive"
              disabled={deleteReceiver.isPending}
              onClick={(event) => {
                event.preventDefault()
                void confirmDelete()
              }}
            >
              Usuń odbiornik
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </section>
  )
}
