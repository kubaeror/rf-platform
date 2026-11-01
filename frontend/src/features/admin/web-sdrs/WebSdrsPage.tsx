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
import { EMPTY_VALUE, formatDateTime, liveStatusLabel } from '@/lib/format'
import type { AdminWebSdrSummary } from '@/types/api'

import { WebSdrDialog } from './WebSdrDialog'
import { useDeleteWebSdr, useUpdateWebSdr, useWebSdrs } from './useWebSdrs'

function statusVariant(status: string) {
  if (status === 'ONLINE') {
    return 'secondary' as const
  }

  if (status === 'OFFLINE') {
    return 'destructive' as const
  }

  return 'outline' as const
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
  return (
    <Table data-testid="web-sdrs-table">
      <TableHeader>
        <TableRow>
          <TableHead>Nazwa</TableHead>
          <TableHead>URL</TableHead>
          <TableHead>Lokalizacja</TableHead>
          <TableHead>Pasma</TableHead>
          <TableHead>Status</TableHead>
          <TableHead>Ostatnie sprawdzenie</TableHead>
          <TableHead>Aktywny</TableHead>
          <TableHead className="text-right">Akcje</TableHead>
        </TableRow>
      </TableHeader>
      <TableBody>
        {receivers.map((receiver) => {
          const href = safeHttpUrl(receiver.url)

          return (
            <TableRow key={receiver.id} data-testid="web-sdr-row">
              <TableCell className="font-medium">{receiver.name}</TableCell>
              <TableCell className="max-w-72 truncate">
                {href ? (
                  <a
                    href={href}
                    target="_blank"
                    rel="noopener noreferrer"
                    className="underline underline-offset-4"
                  >
                    {receiver.url}
                  </a>
                ) : (
                  receiver.url
                )}
              </TableCell>
              <TableCell className="text-muted-foreground">
                {locationLabel(receiver)}
              </TableCell>
              <TableCell className="text-muted-foreground">
                {receiver.bands ?? EMPTY_VALUE}
              </TableCell>
              <TableCell>
                <Badge variant={statusVariant(receiver.status)}>
                  {liveStatusLabel(receiver.status)}
                </Badge>
              </TableCell>
              <TableCell className="text-muted-foreground">
                {formatDateTime(receiver.last_checked_at)}
              </TableCell>
              <TableCell>
                <Badge variant={receiver.is_active ? 'secondary' : 'outline'}>
                  {receiver.is_active ? 'Aktywny' : 'Nieaktywny'}
                </Badge>
              </TableCell>
              <TableCell className="text-right">
                <DropdownMenu>
                  <DropdownMenuTrigger asChild>
                    <Button
                      type="button"
                      variant="ghost"
                      size="icon-sm"
                      aria-label={`Akcje dla ${receiver.name}`}
                    >
                      <Ellipsis aria-hidden="true" />
                    </Button>
                  </DropdownMenuTrigger>
                  <DropdownMenuContent align="end">
                    <DropdownMenuItem onSelect={() => onEdit(receiver)}>
                      Edytuj
                    </DropdownMenuItem>
                    <DropdownMenuItem
                      onSelect={() => onToggleActive(receiver)}
                    >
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
              </TableCell>
            </TableRow>
          )
        })}
      </TableBody>
    </Table>
  )
}

export function WebSdrsPage() {
  const { data, isPending, isError, refetch } = useWebSdrs()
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
    } catch {
      toast.error('Nie udało się zmienić aktywności odbiornika.')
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
    } catch {
      setDeleteError('Nie udało się usunąć odbiornika.')
    }
  }

  return (
    <section
      data-testid="admin-web-sdrs-page"
      aria-labelledby="admin-web-sdrs-title"
      className="flex h-full flex-col gap-4 overflow-y-auto p-6"
    >
      <div className="flex flex-wrap items-start justify-between gap-3">
        <div className="flex flex-col gap-1">
          <h2 id="admin-web-sdrs-title" className="text-lg font-semibold">
            WebSDR
          </h2>
          <p className="text-sm text-muted-foreground">
            Zarządzaj kuratorowaną listą odbiorników WebSDR. Odbiorniki są
            sprawdzane co 5 minut.
          </p>
        </div>
        <Button type="button" onClick={openCreate}>
          Nowy odbiornik
        </Button>
      </div>

      {isError ? (
        <div
          role="alert"
          className="rounded-lg border border-destructive/40 p-3 text-sm text-destructive"
        >
          <p>Nie udało się pobrać listy odbiorników WebSDR.</p>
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
          Ładowanie odbiorników WebSDR…
        </p>
      ) : null}

      {!isPending && !isError && receivers.length === 0 ? (
        <p role="status" className="text-sm text-muted-foreground">
          Brak skonfigurowanych odbiorników WebSDR.
        </p>
      ) : null}

      {!isError && receivers.length > 0 ? (
        <div className="rounded-lg border border-border">
          <ReceiverTable
            receivers={receivers}
            onEdit={openEdit}
            onToggleActive={(receiver) => void toggleActive(receiver)}
            onDelete={(receiver) => {
              setDeleteError(null)
              setDeleteTarget(receiver)
            }}
          />
        </div>
      ) : null}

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
            <DialogTitle>Usuń odbiornik WebSDR</DialogTitle>
            <DialogDescription>
              {deleteTarget
                ? `Czy na pewno usunąć odbiornik ${deleteTarget.name}? Tej operacji nie można cofnąć.`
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
              disabled={deleteReceiver.isPending}
              onClick={() => void confirmDelete()}
            >
              Usuń odbiornik
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>
    </section>
  )
}
