import { useState, type FormEvent } from 'react'
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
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
import { Input } from '@/components/ui/input'
import { Label } from '@/components/ui/label'
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from '@/components/ui/select'
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from '@/components/ui/table'
import { ApiError, apiFetch } from '@/lib/api'
import { EMPTY_VALUE, formatDateTime } from '@/lib/format'
import type {
  BtsOperatorAlias,
  BtsOperatorAliasCreateInput,
  BtsOperatorAliasUpdateInput,
  BtsOperatorAliasesResponse,
  BtsOperatorKey,
} from '@/types/api'

export const BTS_OPERATOR_ALIASES_QUERY_KEY = [
  'admin-bts-operator-aliases',
] as const

const LIST_URI = '/api/v1/admin/bts/operator-aliases'
const DEFAULT_MCC = 260
const MAX_OPERATOR_NAME_CHARS = 120

const OPERATOR_OPTIONS: { value: BtsOperatorKey; label: string }[] = [
  { value: 'plus', label: 'Plus' },
  { value: 't-mobile', label: 'T-Mobile' },
  { value: 'orange', label: 'Orange' },
  { value: 'play', label: 'Play' },
]

function operatorLabel(key: string): string {
  return OPERATOR_OPTIONS.find((option) => option.value === key)?.label ?? key
}

function errorMessage(error: unknown, fallback: string): string {
  return error instanceof ApiError ? error.message : fallback
}

/** Every alias, active or inactive, for the admin table. */
export function useOperatorAliases() {
  return useQuery<BtsOperatorAliasesResponse>({
    queryKey: BTS_OPERATOR_ALIASES_QUERY_KEY,
    queryFn: ({ signal }) =>
      apiFetch<BtsOperatorAliasesResponse>(LIST_URI, { signal }),
  })
}

export function useCreateOperatorAlias() {
  const queryClient = useQueryClient()

  return useMutation<BtsOperatorAlias, ApiError, BtsOperatorAliasCreateInput>({
    mutationFn: (input) =>
      apiFetch<BtsOperatorAlias>(LIST_URI, { method: 'POST', body: input }),
    onSuccess: () => {
      void queryClient.invalidateQueries({
        queryKey: BTS_OPERATOR_ALIASES_QUERY_KEY,
      })
    },
  })
}

export function useUpdateOperatorAlias() {
  const queryClient = useQueryClient()

  return useMutation<
    BtsOperatorAlias,
    ApiError,
    { mcc: number; mnc: number; input: BtsOperatorAliasUpdateInput }
  >({
    mutationFn: ({ mcc, mnc, input }) =>
      apiFetch<BtsOperatorAlias>(`${LIST_URI}/${mcc}/${mnc}`, {
        method: 'PATCH',
        body: input,
      }),
    onSuccess: () => {
      void queryClient.invalidateQueries({
        queryKey: BTS_OPERATOR_ALIASES_QUERY_KEY,
      })
    },
  })
}

export function useDeleteOperatorAlias() {
  const queryClient = useQueryClient()

  return useMutation<void, ApiError, { mcc: number; mnc: number }>({
    mutationFn: ({ mcc, mnc }) =>
      apiFetch<void>(`${LIST_URI}/${mcc}/${mnc}`, { method: 'DELETE' }),
    onSuccess: () => {
      void queryClient.invalidateQueries({
        queryKey: BTS_OPERATOR_ALIASES_QUERY_KEY,
      })
    },
  })
}

function parseMcc(raw: string): number | string {
  const value = raw.trim()
  if (!value) {
    return 'MCC jest wymagane.'
  }

  const parsed = Number(value)
  if (!Number.isInteger(parsed) || parsed < 200 || parsed > 999) {
    return 'MCC musi być liczbą od 200 do 999.'
  }

  return parsed
}

function parseMnc(raw: string): number | string {
  const value = raw.trim()
  if (!value) {
    return 'MNC jest wymagane.'
  }

  const parsed = Number(value)
  if (!Number.isInteger(parsed) || parsed < 0 || parsed > 999) {
    return 'MNC musi być liczbą od 0 do 999.'
  }

  return parsed
}

interface AliasDialogProps {
  open: boolean
  alias?: BtsOperatorAlias | null
  onOpenChange: (open: boolean) => void
}

function AliasDialog({ open, alias, onOpenChange }: AliasDialogProps) {
  const createAlias = useCreateOperatorAlias()
  const updateAlias = useUpdateOperatorAlias()

  const [mcc, setMcc] = useState(String(DEFAULT_MCC))
  const [mnc, setMnc] = useState('')
  const [operatorKey, setOperatorKey] = useState<BtsOperatorKey>('plus')
  const [operatorName, setOperatorName] = useState('')
  const [active, setActive] = useState(true)
  const [error, setError] = useState<string | null>(null)

  const isEdit = alias !== null && alias !== undefined
  const pending = createAlias.isPending || updateAlias.isPending

  const [previousSync, setPreviousSync] = useState<{
    open: boolean
    alias: typeof alias
  } | null>(null)

  // Populate the form when the dialog opens, during render so the first paint
  // already shows the alias being edited.
  if (!previousSync || previousSync.open !== open || previousSync.alias !== alias) {
    setPreviousSync({ open, alias })
    setError(null)

    if (open) {
      if (alias) {
        setMcc(String(alias.mcc))
        setMnc(String(alias.mnc))
        setOperatorKey(alias.operator_key)
        setOperatorName(alias.operator_name ?? '')
        setActive(alias.is_active)
      } else {
        setMcc(String(DEFAULT_MCC))
        setMnc('')
        setOperatorKey('plus')
        setOperatorName('')
        setActive(true)
      }
    }
  }

  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()
    setError(null)

    const mccValue = parseMcc(mcc)
    if (typeof mccValue === 'string') {
      setError(mccValue)
      return
    }

    const mncValue = parseMnc(mnc)
    if (typeof mncValue === 'string') {
      setError(mncValue)
      return
    }

    const name = operatorName.trim()
    if (name.length > MAX_OPERATOR_NAME_CHARS) {
      setError(
        `Nazwa operatora może mieć najwyżej ${MAX_OPERATOR_NAME_CHARS} znaków.`,
      )
      return
    }

    try {
      if (alias) {
        await updateAlias.mutateAsync({
          mcc: alias.mcc,
          mnc: alias.mnc,
          input: {
            operator_key: operatorKey,
            operator_name: name || null,
            is_active: active,
          },
        })
        toast.success('Alias MNC został zapisany.')
      } else {
        await createAlias.mutateAsync({
          mcc: mccValue,
          mnc: mncValue,
          operator_key: operatorKey,
          operator_name: name || null,
          is_active: active,
        })
        toast.success('Alias MNC został dodany.')
      }

      onOpenChange(false)
    } catch (submitError) {
      setError(
        errorMessage(
          submitError,
          isEdit ? 'Nie udało się zapisać aliasu MNC.' : 'Nie udało się dodać aliasu MNC.',
        ),
      )
    }
  }

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent>
        <DialogHeader>
          <DialogTitle>
            {isEdit ? 'Edytuj alias MNC' : 'Nowy alias MNC'}
          </DialogTitle>
          <DialogDescription>
            {isEdit
              ? 'Zmień operatora lub aktywność aliasu. MCC i MNC są kluczem aliasu.'
              : 'Przypisz MNC do zweryfikowanego operatora. Alias nadpisuje wbudowaną mapę matchera.'}
          </DialogDescription>
        </DialogHeader>

        {error ? (
          <p
            role="alert"
            className="rounded-lg border border-destructive/40 p-2 text-sm text-destructive"
          >
            {error}
          </p>
        ) : null}

        <form className="flex flex-col gap-3" onSubmit={submit}>
          <div className="grid gap-3 sm:grid-cols-2">
            <div className="flex flex-col gap-1.5">
              <Label htmlFor="operator-alias-mcc">MCC</Label>
              <Input
                id="operator-alias-mcc"
                inputMode="numeric"
                value={mcc}
                onChange={(event) => setMcc(event.target.value)}
                disabled={isEdit}
                autoComplete="off"
              />
            </div>
            <div className="flex flex-col gap-1.5">
              <Label htmlFor="operator-alias-mnc">MNC</Label>
              <Input
                id="operator-alias-mnc"
                inputMode="numeric"
                value={mnc}
                onChange={(event) => setMnc(event.target.value)}
                disabled={isEdit}
                autoComplete="off"
              />
            </div>
          </div>

          <div className="flex flex-col gap-1.5">
            <Label htmlFor="operator-alias-operator">Operator</Label>
            <Select
              value={operatorKey}
              onValueChange={(value) => setOperatorKey(value as BtsOperatorKey)}
            >
              <SelectTrigger
                id="operator-alias-operator"
                aria-label="Operator"
              >
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                {OPERATOR_OPTIONS.map((option) => (
                  <SelectItem key={option.value} value={option.value}>
                    {option.label}
                  </SelectItem>
                ))}
              </SelectContent>
            </Select>
          </div>

          <div className="flex flex-col gap-1.5">
            <Label htmlFor="operator-alias-name">
              Nazwa operatora (opcjonalnie)
            </Label>
            <Input
              id="operator-alias-name"
              value={operatorName}
              onChange={(event) => setOperatorName(event.target.value)}
              autoComplete="off"
            />
          </div>

          <div className="flex items-center gap-2">
            <input
              id="operator-alias-active"
              type="checkbox"
              className="size-4 rounded border-input accent-primary"
              checked={active}
              onChange={(event) => setActive(event.target.checked)}
            />
            <Label htmlFor="operator-alias-active">Alias aktywny</Label>
          </div>

          <DialogFooter>
            <Button
              type="button"
              variant="outline"
              onClick={() => onOpenChange(false)}
            >
              Anuluj
            </Button>
            <Button type="submit" disabled={pending}>
              Zapisz alias
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  )
}

function AliasTable({
  aliases,
  onEdit,
  onToggleActive,
  onDelete,
}: {
  aliases: BtsOperatorAlias[]
  onEdit: (alias: BtsOperatorAlias) => void
  onToggleActive: (alias: BtsOperatorAlias) => void
  onDelete: (alias: BtsOperatorAlias) => void
}) {
  return (
    <Table data-testid="operator-aliases-table">
      <TableHeader>
        <TableRow>
          <TableHead>MCC</TableHead>
          <TableHead>MNC</TableHead>
          <TableHead>Operator</TableHead>
          <TableHead>Nazwa operatora</TableHead>
          <TableHead>Status</TableHead>
          <TableHead>Aktualizacja</TableHead>
          <TableHead className="text-right">Akcje</TableHead>
        </TableRow>
      </TableHeader>
      <TableBody>
        {aliases.map((alias) => (
          <TableRow
            key={`${alias.mcc}/${alias.mnc}`}
            data-testid="operator-alias-row"
          >
            <TableCell>{alias.mcc}</TableCell>
            <TableCell>{alias.mnc}</TableCell>
            <TableCell className="font-medium">
              {operatorLabel(alias.operator_key)}
            </TableCell>
            <TableCell className="text-muted-foreground">
              {alias.operator_name ?? EMPTY_VALUE}
            </TableCell>
            <TableCell>
              <div className="flex flex-wrap gap-1">
                <Badge variant={alias.is_active ? 'secondary' : 'outline'}>
                  {alias.is_active ? 'Aktywny' : 'Nieaktywny'}
                </Badge>
                {alias.mcc !== DEFAULT_MCC ? (
                  <Badge variant="outline">
                    Nie stosowany przez matcher (tylko MCC 260)
                  </Badge>
                ) : null}
              </div>
            </TableCell>
            <TableCell className="text-muted-foreground">
              {formatDateTime(alias.updated_at)}
            </TableCell>
            <TableCell className="text-right">
              <div className="flex flex-wrap justify-end gap-1">
                <Button
                  type="button"
                  variant="ghost"
                  size="sm"
                  aria-label={`Edytuj alias ${alias.mcc}/${alias.mnc}`}
                  onClick={() => onEdit(alias)}
                >
                  Edytuj
                </Button>
                <Button
                  type="button"
                  variant="ghost"
                  size="sm"
                  aria-label={`${
                    alias.is_active ? 'Dezaktywuj' : 'Aktywuj'
                  } alias ${alias.mcc}/${alias.mnc}`}
                  onClick={() => onToggleActive(alias)}
                >
                  {alias.is_active ? 'Dezaktywuj' : 'Aktywuj'}
                </Button>
                <Button
                  type="button"
                  variant="ghost"
                  size="sm"
                  aria-label={`Usuń alias ${alias.mcc}/${alias.mnc}`}
                  onClick={() => onDelete(alias)}
                >
                  Usuń
                </Button>
              </div>
            </TableCell>
          </TableRow>
        ))}
      </TableBody>
    </Table>
  )
}

export function OperatorAliasesPage() {
  const { data, isPending, isError, refetch } = useOperatorAliases()
  const updateAlias = useUpdateOperatorAlias()
  const deleteAlias = useDeleteOperatorAlias()

  const aliases = data?.aliases ?? []
  const [dialogOpen, setDialogOpen] = useState(false)
  const [editing, setEditing] = useState<BtsOperatorAlias | null>(null)
  const [deleteTarget, setDeleteTarget] = useState<BtsOperatorAlias | null>(
    null,
  )
  const [deleteError, setDeleteError] = useState<string | null>(null)

  function openCreate() {
    setEditing(null)
    setDialogOpen(true)
  }

  function openEdit(alias: BtsOperatorAlias) {
    setEditing(alias)
    setDialogOpen(true)
  }

  async function toggleActive(alias: BtsOperatorAlias) {
    try {
      await updateAlias.mutateAsync({
        mcc: alias.mcc,
        mnc: alias.mnc,
        input: { is_active: !alias.is_active },
      })
      toast.success(
        alias.is_active
          ? 'Alias MNC został dezaktywowany.'
          : 'Alias MNC został aktywowany.',
      )
    } catch {
      toast.error('Nie udało się zmienić aktywności aliasu MNC.')
    }
  }

  async function confirmDelete() {
    if (!deleteTarget) {
      return
    }

    setDeleteError(null)

    try {
      await deleteAlias.mutateAsync({
        mcc: deleteTarget.mcc,
        mnc: deleteTarget.mnc,
      })
      toast.success('Alias MNC został usunięty.')
      setDeleteTarget(null)
    } catch {
      setDeleteError('Nie udało się usunąć aliasu MNC.')
    }
  }

  return (
    <section
      data-testid="admin-operator-aliases-page"
      aria-labelledby="admin-operator-aliases-title"
      className="flex h-full flex-col gap-4 overflow-y-auto p-6"
    >
      <div className="flex flex-wrap items-start justify-between gap-3">
        <div className="flex flex-col gap-1">
          <h2 id="admin-operator-aliases-title" className="text-lg font-semibold">
            Aliasy MNC/operatorów
          </h2>
          <p className="max-w-2xl text-sm text-muted-foreground">
            Mapowanie MNC na zweryfikowanego operatora dla matchera BTS.
            Aktywny alias nadpisuje wbudowaną mapę; nieznany MNC pozostaje
            nieprzypisany. Zmiany zaczną obowiązywać przy następnym uruchomieniu
            matchera BTS (co godzinę). Matcher stosuje wyłącznie aliasy z MCC
            260 — alias z innym MCC nie jest stosowany przez matcher.
          </p>
        </div>
        <Button type="button" onClick={openCreate}>
          Dodaj alias
        </Button>
      </div>

      {isError ? (
        <div
          role="alert"
          className="rounded-lg border border-destructive/40 p-3 text-sm text-destructive"
        >
          <p>Nie udało się pobrać aliasów MNC.</p>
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
          Ładowanie aliasów MNC…
        </p>
      ) : null}

      {!isPending && !isError && aliases.length === 0 ? (
        <p role="status" className="text-sm text-muted-foreground">
          Brak aliasów MNC. Matcher używa wbudowanej mapy operatorów.
        </p>
      ) : null}

      {!isError && aliases.length > 0 ? (
        <div className="rounded-lg border border-border">
          <AliasTable
            aliases={aliases}
            onEdit={openEdit}
            onToggleActive={(alias) => void toggleActive(alias)}
            onDelete={(alias) => {
              setDeleteError(null)
              setDeleteTarget(alias)
            }}
          />
        </div>
      ) : null}

      <AliasDialog
        open={dialogOpen}
        alias={editing}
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
            <DialogTitle>Usuń alias MNC</DialogTitle>
            <DialogDescription>
              {deleteTarget
                ? `Czy na pewno usunąć alias ${deleteTarget.mcc}/${deleteTarget.mnc}? Następny przebieg matchera wróci do wbudowanej mapy operatorów.`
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
              disabled={deleteAlias.isPending}
              onClick={() => void confirmDelete()}
            >
              Usuń alias
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>
    </section>
  )
}
