import { useEffect, useRef, useState, type FormEvent } from 'react'
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { toast } from 'sonner'

import {
  DataTable,
  type DataTableColumn,
} from '@/components/data/data-table'
import { EmptyState } from '@/components/data/empty-state'
import { ErrorState } from '@/components/data/error-state'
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
import { Button } from '@/components/ui/button'
import { Checkbox } from '@/components/ui/checkbox'
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from '@/components/ui/dialog'
import { Field } from '@/components/ui/field'
import { Input } from '@/components/ui/input'
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from '@/components/ui/select'
import { ApiError, apiFetch } from '@/lib/api'
import { apiErrorMessage } from '@/lib/apiErrors'
import { EMPTY_VALUE, formatDateTime } from '@/lib/format'
import { labelOf } from '@/lib/labels'
import type {
  BtsOperatorAlias,
  BtsOperatorAliasCreateInput,
  BtsOperatorAliasUpdateInput,
  BtsOperatorAliasesResponse,
  BtsOperatorKey,
} from '@/types/api'

import { RawCode } from '../adminLabels'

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
  return (
    OPERATOR_OPTIONS.find((option) => option.value === key)?.label ??
    labelOf('btsOperator', key)
  )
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

type AliasField = 'mcc' | 'mnc' | 'name'
type AliasFieldErrors = Partial<Record<AliasField, string>>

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
  const [fieldErrors, setFieldErrors] = useState<AliasFieldErrors>({})
  const [error, setError] = useState<string | null>(null)

  const mccRef = useRef<HTMLInputElement>(null)
  const mncRef = useRef<HTMLInputElement>(null)
  const nameRef = useRef<HTMLInputElement>(null)
  const errorRef = useRef<HTMLParagraphElement>(null)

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
    setFieldErrors({})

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

  useEffect(() => {
    if (!error) {
      return
    }

    errorRef.current?.focus()
    errorRef.current?.scrollIntoView?.({ block: 'center' })
  }, [error])

  function clearFieldError(field: AliasField) {
    setError(null)
    setFieldErrors((previous) => {
      if (!previous[field]) {
        return previous
      }

      const next = { ...previous }
      delete next[field]
      return next
    })
  }

  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()
    setError(null)

    const errors: AliasFieldErrors = {}
    const mccValue = parseMcc(mcc)
    if (typeof mccValue === 'string') {
      errors.mcc = mccValue
    }

    const mncValue = parseMnc(mnc)
    if (typeof mncValue === 'string') {
      errors.mnc = mncValue
    }

    const name = operatorName.trim()
    if (name.length > MAX_OPERATOR_NAME_CHARS) {
      errors.name = `Nazwa operatora może mieć najwyżej ${MAX_OPERATOR_NAME_CHARS} znaków.`
    }

    if (errors.mcc || errors.mnc || errors.name) {
      setFieldErrors(errors)

      if (errors.mcc) {
        mccRef.current?.focus()
      } else if (errors.mnc) {
        mncRef.current?.focus()
      } else {
        nameRef.current?.focus()
      }
      return
    }

    if (typeof mccValue !== 'number' || typeof mncValue !== 'number') {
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
        apiErrorMessage(
          submitError,
          isEdit
            ? 'Nie udało się zapisać aliasu MNC.'
            : 'Nie udało się dodać aliasu MNC.',
        ),
      )
    }
  }

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent data-testid="operator-alias-dialog">
        <DialogHeader>
          <DialogTitle>
            {isEdit ? 'Edytuj alias MNC' : 'Nowy alias MNC'}
          </DialogTitle>
          <DialogDescription>
            {isEdit
              ? 'Zmień operatora lub aktywność aliasu. MCC i MNC są kluczem aliasu.'
              : 'Przypisz MNC do zweryfikowanego operatora. Alias nadpisuje wbudowaną mapę dopasowywania BTS.'}
          </DialogDescription>
        </DialogHeader>

        {error ? (
          <p
            ref={errorRef}
            tabIndex={-1}
            role="alert"
            className="rounded-lg border border-destructive/40 p-2 text-sm break-words text-destructive outline-none focus-visible:ring-3 focus-visible:ring-ring/50"
          >
            {error}
          </p>
        ) : null}

        <form
          className="flex min-w-0 flex-col gap-3"
          noValidate
          onSubmit={submit}
        >
          <div className="grid min-w-0 gap-3 sm:grid-cols-2">
            <Field
              id="operator-alias-mcc"
              label="MCC"
              error={fieldErrors.mcc}
              className="min-w-0"
            >
              {({ id, ...controlProps }) => (
                <Input
                  ref={mccRef}
                  {...controlProps}
                  id={id}
                  inputMode="numeric"
                  value={mcc}
                  onChange={(event) => {
                    setMcc(event.target.value)
                    clearFieldError('mcc')
                  }}
                  disabled={isEdit}
                  autoComplete="off"
                />
              )}
            </Field>
            <Field
              id="operator-alias-mnc"
              label="MNC"
              error={fieldErrors.mnc}
              className="min-w-0"
            >
              {({ id, ...controlProps }) => (
                <Input
                  ref={mncRef}
                  {...controlProps}
                  id={id}
                  inputMode="numeric"
                  value={mnc}
                  onChange={(event) => {
                    setMnc(event.target.value)
                    clearFieldError('mnc')
                  }}
                  disabled={isEdit}
                  autoComplete="off"
                />
              )}
            </Field>
          </div>

          <Field
            id="operator-alias-operator"
            label="Operator"
            className="min-w-0"
          >
            {({ id, ...controlProps }) => (
              <Select
                value={operatorKey}
                onValueChange={(value) =>
                  setOperatorKey(value as BtsOperatorKey)
                }
              >
                <SelectTrigger
                  id={id}
                  {...controlProps}
                  aria-label="Operator"
                  className="w-full min-w-0"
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
            )}
          </Field>

          <Field
            id="operator-alias-name"
            label="Nazwa operatora (opcjonalnie)"
            error={fieldErrors.name}
            className="min-w-0"
          >
            {({ id, ...controlProps }) => (
              <Input
                ref={nameRef}
                {...controlProps}
                id={id}
                value={operatorName}
                onChange={(event) => {
                  setOperatorName(event.target.value)
                  clearFieldError('name')
                }}
                autoComplete="off"
              />
            )}
          </Field>

          <Checkbox
            id="operator-alias-active"
            label="Alias aktywny"
            checked={active}
            onCheckedChange={setActive}
            disabled={pending}
          />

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
  const columns: DataTableColumn<BtsOperatorAlias>[] = [
    {
      id: 'mcc',
      header: 'MCC',
      mobile: 'meta',
      cell: (alias) => <RawCode>{alias.mcc}</RawCode>,
    },
    {
      id: 'mnc',
      header: 'MNC',
      mobile: 'meta',
      cell: (alias) => <RawCode>{alias.mnc}</RawCode>,
    },
    {
      id: 'operator',
      header: 'Operator',
      mobile: 'title',
      cell: (alias) => (
        <span className="min-w-0 break-words font-medium">
          {operatorLabel(alias.operator_key)}
        </span>
      ),
    },
    {
      id: 'name',
      header: 'Nazwa operatora',
      mobile: 'body',
      cell: (alias) => (
        <span className="min-w-0 break-words text-muted-foreground">
          {alias.operator_name ?? EMPTY_VALUE}
        </span>
      ),
    },
    {
      id: 'status',
      header: 'Status',
      mobile: 'body',
      cell: (alias) => (
        <div className="flex min-w-0 flex-wrap items-start gap-1">
          <StatusBadge tone={alias.is_active ? 'success' : 'neutral'}>
            {alias.is_active ? 'Aktywny' : 'Nieaktywny'}
          </StatusBadge>
          {alias.mcc !== DEFAULT_MCC ? (
            <StatusBadge tone="warning">
              Nie stosowany (tylko MCC 260)
            </StatusBadge>
          ) : null}
        </div>
      ),
    },
    {
      id: 'updated',
      header: 'Aktualizacja',
      mobile: 'meta',
      cell: (alias) => (
        <span className="whitespace-normal text-muted-foreground">
          {formatDateTime(alias.updated_at)}
        </span>
      ),
    },
    {
      id: 'actions',
      header: 'Akcje',
      align: 'right',
      mobile: 'actions',
      cell: (alias) => (
        <div className="flex min-w-0 flex-wrap justify-end gap-1">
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
      ),
    },
  ]

  return (
    <div data-testid="operator-aliases-table" className="min-w-0">
      <DataTable
        rows={aliases}
        columns={columns}
        rowKey={(alias) => `${alias.mcc}/${alias.mnc}`}
        rowTestId={() => 'operator-alias-row'}
        rowAttributes={(alias) => ({
          'data-alias': `${alias.mcc}/${alias.mnc}`,
        })}
        ariaLabel="Aliasy MNC operatorów"
      />
    </div>
  )
}

export function OperatorAliasesPage() {
  const { data, isPending, isError, error, refetch } = useOperatorAliases()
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
    } catch (toggleError) {
      toast.error(
        apiErrorMessage(
          toggleError,
          'Nie udało się zmienić aktywności aliasu MNC.',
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
      await deleteAlias.mutateAsync({
        mcc: deleteTarget.mcc,
        mnc: deleteTarget.mnc,
      })
      toast.success('Alias MNC został usunięty.')
      setDeleteTarget(null)
    } catch (deleteFailure) {
      setDeleteError(
        apiErrorMessage(
          deleteFailure,
          'Nie udało się usunąć aliasu MNC.',
        ),
      )
    }
  }

  const queryPending = isPending && !data
  const queryError = isError && aliases.length === 0
  const queryEmpty = !isPending && !isError && aliases.length === 0

  return (
    <section
      data-testid="admin-operator-aliases-page"
      aria-label="Aliasy MNC/operatorów"
      className="@container flex min-w-0 flex-col gap-4"
    >
      <PageHeader
        title="Aliasy MNC/operatorów"
        description="Mapowanie MNC na zweryfikowanego operatora dla dopasowywania BTS. Aktywny alias nadpisuje wbudowaną mapę; nieznany MNC pozostaje nieprzypisany. Zmiany zaczną obowiązywać przy następnym uruchomieniu dopasowywania BTS (co godzinę). Stosowane są wyłącznie aliasy z MCC 260 — alias z innym MCC nie jest używany."
        actions={
          <Button type="button" onClick={openCreate}>
            Dodaj alias
          </Button>
        }
      />

      <QueryState
        isPending={queryPending}
        isError={queryError}
        error={error}
        onRetry={() => refetch({ throwOnError: true })}
        errorFallback="Nie udało się pobrać aliasów MNC."
        isEmpty={queryEmpty}
        loading={<LoadingState variant="table" />}
        empty={
          <EmptyState
            title="Brak aliasów MNC."
            description="Dopasowywanie BTS używa wbudowanej mapy operatorów."
          />
        }
      >
        <div className="flex min-w-0 flex-col gap-3">
          {isError ? (
            <ErrorState
              message={apiErrorMessage(
                error,
                'Nie udało się odświeżyć listy aliasów MNC. Pokazuję ostatnie znane dane.',
              )}
              onRetry={() => refetch({ throwOnError: true })}
            />
          ) : null}

          {aliases.length > 0 ? (
            <AliasTable
              aliases={aliases}
              onEdit={openEdit}
              onToggleActive={(alias) => void toggleActive(alias)}
              onDelete={(alias) => {
                setDeleteError(null)
                setDeleteTarget(alias)
              }}
            />
          ) : null}
        </div>
      </QueryState>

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

      <AlertDialog
        open={deleteTarget !== null}
        onOpenChange={(open) => {
          if (!open) {
            setDeleteTarget(null)
            setDeleteError(null)
          }
        }}
      >
        <AlertDialogContent data-testid="operator-alias-delete-confirm">
          <AlertDialogHeader>
            <AlertDialogTitle>Usuń alias MNC</AlertDialogTitle>
            <AlertDialogDescription>
              {deleteTarget
                ? `Czy na pewno usunąć alias ${deleteTarget.mcc}/${deleteTarget.mnc}? Następny przebieg dopasowywania BTS wróci do wbudowanej mapy operatorów.`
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
              disabled={deleteAlias.isPending}
              onClick={() => {
                setDeleteTarget(null)
                setDeleteError(null)
              }}
            >
              Anuluj
            </AlertDialogCancel>
            <AlertDialogAction
              variant="destructive"
              disabled={deleteAlias.isPending}
              onClick={(event) => {
                event.preventDefault()
                void confirmDelete()
              }}
            >
              Usuń alias
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </section>
  )
}
