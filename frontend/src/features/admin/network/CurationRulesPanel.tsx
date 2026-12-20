import { useState } from 'react'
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
import { EMPTY_VALUE, formatDateTime } from '@/lib/format'
import type { NetworkCurationRule } from '@/types/api'

import {
  curationActionLabel,
  useDeleteNetworkCuration,
  useNetworkAdminRules,
} from './useNetworkAdmin'

function truncateKey(value: string): string {
  return value.length > 16 ? `${value.slice(0, 16)}…` : value
}

export function CurationRulesPanel() {
  const { data, isPending, isError, error, refetch } = useNetworkAdminRules()
  const deleteCuration = useDeleteNetworkCuration()
  const [confirmRule, setConfirmRule] = useState<NetworkCurationRule | null>(
    null,
  )
  const rules = data ?? []
  const queryPending = isPending && !data
  const queryError = isError && !data
  const pending = deleteCuration.isPending

  const columns: DataTableColumn<NetworkCurationRule>[] = [
    {
      id: 'action',
      header: 'Akcja',
      mobile: 'title',
      cell: (rule) => (
        <div className="flex min-w-0 flex-col gap-0.5">
          <span className="font-medium break-words">
            {curationActionLabel(rule.action)}
          </span>
          <code className="text-xs break-all text-muted-foreground">
            {rule.action}
          </code>
        </div>
      ),
    },
    {
      id: 'id',
      header: 'ID',
      mobile: 'meta',
      cell: (rule) => (
        <span className="tabular-nums">{rule.id}</span>
      ),
    },
    {
      id: 'entity',
      header: 'Encja',
      mobile: 'meta',
      cell: (rule) => (
        <div className="flex min-w-0 flex-col gap-0.5 text-xs">
          <span className="font-medium break-words">{rule.entity_type}</span>
          <span className="flex flex-wrap items-center gap-1 text-muted-foreground">
            <span>Encja ID:</span>
            <span>{rule.entity_id ?? EMPTY_VALUE}</span>
          </span>
          {rule.target_id !== null ? (
            <span className="flex flex-wrap items-center gap-1 text-muted-foreground">
              <span>Cel:</span>
              <span>{rule.target_id}</span>
            </span>
          ) : null}
          {rule.conflict_key ? (
            <code
              title={rule.conflict_key}
              className="break-all text-muted-foreground"
            >
              {truncateKey(rule.conflict_key)}
            </code>
          ) : null}
        </div>
      ),
    },
    {
      id: 'reason',
      header: 'Powód',
      mobile: 'body',
      cell: (rule) => (
        <span className="text-xs break-words [overflow-wrap:anywhere]">
          {rule.reason}
        </span>
      ),
    },
    {
      id: 'actor',
      header: 'Aktor',
      mobile: 'meta',
      cell: (rule) => (
        <code className="text-xs break-all text-muted-foreground">
          {rule.actor_user_id ?? EMPTY_VALUE}
        </code>
      ),
    },
    {
      id: 'active',
      header: 'Stan',
      mobile: 'meta',
      cell: (rule) => (
        <StatusBadge tone={rule.active ? 'success' : 'neutral'}>
          {rule.active ? 'Aktywna' : 'Nieaktywna'}
        </StatusBadge>
      ),
    },
    {
      id: 'created',
      header: 'Utworzono',
      mobile: 'meta',
      cell: (rule) => (
        <span className="text-xs break-words text-muted-foreground">
          {formatDateTime(rule.created_at)}
        </span>
      ),
    },
    {
      id: 'actions',
      header: 'Akcje',
      mobile: 'actions',
      cell: (rule) => (
        <Button
          type="button"
          variant="outline"
          size="sm"
          disabled={pending}
          onClick={() => setConfirmRule(rule)}
        >
          Dezaktywuj
        </Button>
      ),
    },
  ]

  async function handleConfirm() {
    if (!confirmRule) {
      return
    }
    const rule = confirmRule
    try {
      await deleteCuration.mutateAsync(rule.id)
      toast.success('Dezaktywowano regułę korekty.')
      setConfirmRule(null)
    } catch (caught) {
      toast.error(
        apiErrorMessage(
          caught,
          'Nie udało się dezaktywować reguły korekty.',
        ),
      )
      setConfirmRule(null)
    }
  }

  return (
    <section
      data-testid="network-admin-rules"
      aria-labelledby="network-admin-rules-heading"
      className="flex min-w-0 flex-col gap-4"
    >
      <h2
        id="network-admin-rules-heading"
        className="text-lg font-semibold tracking-tight text-foreground break-words"
      >
        Aktywne reguły korekty
      </h2>
      <p className="text-xs break-words text-muted-foreground">
        Reguły decydują o widoczności i dokładności encji sieciowych w
        publicznych API, kafelkach i eksportach. Dezaktywacja jest miękka —
        reguła pozostaje w audycie.
      </p>

      <QueryState
        isPending={queryPending}
        isError={queryError}
        error={error}
        onRetry={() => refetch({ throwOnError: true })}
        errorFallback="Nie udało się pobrać aktywnych reguł korekty."
        isEmpty={!queryPending && !queryError && rules.length === 0}
        loading={<LoadingState variant="table" />}
        empty={
          <EmptyState
            title="Brak aktywnych reguł korekty"
            description="Nie ma obecnie aktywnych reguł ukrywania, scalania, przybliżania ani odrzucania konfliktów."
          />
        }
      >
        <div className="flex min-w-0 flex-col gap-3">
          {isError && data ? (
            <ErrorState
              message="Nie udało się odświeżyć listy reguł. Pokazuję ostatnie znane dane."
              onRetry={() => refetch({ throwOnError: true })}
            />
          ) : null}

          {rules.length > 0 ? (
            <div data-testid="network-rules-table" className="min-w-0">
              <DataTable
                rows={rules}
                columns={columns}
                rowKey={(rule) => rule.id}
                rowTestId={(rule) => `network-rule-${rule.id}`}
                ariaLabel="Aktywne reguły korekty"
              />
            </div>
          ) : null}
        </div>
      </QueryState>

      <AlertDialog
        open={confirmRule !== null}
        onOpenChange={(open) => {
          if (!open && !pending) {
            setConfirmRule(null)
          }
        }}
      >
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>Dezaktywować regułę?</AlertDialogTitle>
            <AlertDialogDescription>
              {confirmRule
                ? `Reguła „${curationActionLabel(confirmRule.action)}” dla ${confirmRule.entity_type} zostanie oznaczona jako nieaktywna. Publiczne dane wrócą do stanu sprzed tej korekty.`
                : ''}
            </AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel disabled={pending}>Anuluj</AlertDialogCancel>
            <AlertDialogAction
              disabled={pending}
              aria-busy={pending || undefined}
              onClick={(event) => {
                event.preventDefault()
                void handleConfirm()
              }}
            >
              Dezaktywuj
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </section>
  )
}
