import { useState } from 'react'
import { Link } from 'react-router-dom'
import { toast } from 'sonner'

import { EmptyState } from '@/components/data/empty-state'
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
import { Card, CardContent } from '@/components/ui/card'
import { Checkbox } from '@/components/ui/checkbox'
import { apiErrorMessage } from '@/lib/apiErrors'
import { EMPTY_VALUE, formatDateTime } from '@/lib/format'
import type { FeatureFlagRow } from '@/types/api'

import { RawCode } from '../adminLabels'
import { useFlags, useUpdateFlag } from './useFlags'

const FLAG_LABELS: Record<string, string> = {
  maintenance_mode: 'Tryb konserwacji',
  read_only_mode: 'Tryb tylko do odczytu',
  experimental_map_layers: 'Eksperymentalne warstwy mapy',
}

interface ConfirmationCopy {
  title: string
  description: string
  action: string
}

const CONFIRMATIONS: Record<string, ConfirmationCopy> = {
  maintenance_mode: {
    title: 'Włączyć tryb konserwacji?',
    description:
      'Użytkownicy stracą dostęp do aplikacji i API (poza logowaniem, wylogowaniem i zmianą hasła). Administratorzy nadal mają pełny dostęp.',
    action: 'Włącz tryb konserwacji',
  },
  read_only_mode: {
    title: 'Włączyć tryb tylko do odczytu?',
    description:
      'Użytkownicy stracą dostęp do zapisywania zmian — odczyt danych i podgląd mapy pozostaną dostępne. Administratorzy nadal mogą zapisywać.',
    action: 'Włącz tryb tylko do odczytu',
  },
}

function flagLabel(flag: FeatureFlagRow): string {
  return FLAG_LABELS[flag.key] ?? flag.key
}

export function FlagsPage() {
  const { data, isPending, isError, error, refetch } = useFlags()
  const updateFlag = useUpdateFlag()
  const [mutatingKey, setMutatingKey] = useState<string | null>(null)
  const [confirmFlag, setConfirmFlag] = useState<FeatureFlagRow | null>(null)

  const flags = data?.flags ?? []
  const queryPending = isPending && !data

  async function commitFlag(key: string, enabled: boolean) {
    setMutatingKey(key)
    try {
      await updateFlag.mutateAsync({ key, enabled })
      const label = FLAG_LABELS[key] ?? key
      toast.success(`Zapisano flagę „${label}”.`)
    } catch (caught) {
      toast.error(
        apiErrorMessage(caught, 'Nie udało się zapisać flagi systemu.'),
      )
    } finally {
      setMutatingKey(null)
    }
  }

  function handleToggle(flag: FeatureFlagRow, next: boolean) {
    if (next && CONFIRMATIONS[flag.key]) {
      setConfirmFlag(flag)
      return
    }
    void commitFlag(flag.key, next)
  }

  async function handleConfirm() {
    if (!confirmFlag) {
      return
    }
    const flag = confirmFlag
    setConfirmFlag(null)
    await commitFlag(flag.key, true)
  }

  const confirmation = confirmFlag ? CONFIRMATIONS[confirmFlag.key] : null

  return (
    <section
      data-testid="admin-flags-page"
      aria-label="Flagi systemu"
      className="@container flex min-w-0 flex-col gap-4"
    >
      <PageHeader
        title="Flagi systemu"
        description="Przełączniki trybów operacyjnych i funkcji eksperymentalnych. Zmiany działają natychmiast w tej instancji; inne repliki API najpóźniej po 5 sekundach."
        actions={
          <Button asChild variant="outline" size="sm">
            <Link to="/admin/audit" data-testid="flags-audit-link">
              Dziennik audytu
            </Link>
          </Button>
        }
      />

      <QueryState
        isPending={queryPending}
        isError={isError && !data}
        error={error}
        onRetry={() => refetch({ throwOnError: true })}
        errorFallback="Nie udało się pobrać flag systemu."
        isEmpty={!queryPending && !isError && flags.length === 0}
        empty={
          <EmptyState
            title="Brak flag systemu"
            description="Nie skonfigurowano żadnych flag operacyjnych."
          />
        }
        loading={
          <div className="flex min-w-0 flex-col gap-3">
            <LoadingState variant="cards" />
          </div>
        }
      >
        <ul className="flex min-w-0 flex-col gap-3">
          {flags.map((flag) => (
            <li key={flag.key} className="min-w-0">
              <Card
                data-testid={`flag-row-${flag.key}`}
                className="min-w-0 gap-0 py-0"
              >
                <CardContent className="flex min-w-0 flex-col gap-3 p-4">
                  <div className="flex min-w-0 flex-wrap items-start justify-between gap-3">
                    <div className="flex min-w-0 flex-1 basis-56 flex-col gap-1.5">
                      <Checkbox
                        id={`flag-toggle-${flag.key}`}
                        label={flagLabel(flag)}
                        checked={flag.enabled}
                        disabled={mutatingKey !== null}
                        onCheckedChange={(checked) =>
                          handleToggle(flag, checked)
                        }
                      />
                      <RawCode className="ml-7">{flag.key}</RawCode>
                    </div>
                    <StatusBadge
                      tone={flag.enabled ? 'warning' : 'neutral'}
                      data-testid={`flag-status-${flag.key}`}
                    >
                      {flag.enabled ? 'Włączona' : 'Wyłączona'}
                    </StatusBadge>
                  </div>
                  <p className="text-sm break-words text-muted-foreground">
                    {flag.description}
                  </p>
                  <p
                    data-testid={`flag-updated-${flag.key}`}
                    className="text-xs break-words text-muted-foreground"
                  >
                    Ostatnia zmiana:{' '}
                    {flag.updated_by_username ?? EMPTY_VALUE} ·{' '}
                    {formatDateTime(flag.updated_at)}
                  </p>
                </CardContent>
              </Card>
            </li>
          ))}
        </ul>
      </QueryState>

      <AlertDialog
        open={confirmFlag !== null}
        onOpenChange={(open) => {
          if (!open) {
            setConfirmFlag(null)
          }
        }}
      >
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>
              {confirmation?.title ?? 'Włączyć flagę?'}
            </AlertDialogTitle>
            <AlertDialogDescription>
              {confirmation?.description ?? ''}
            </AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel disabled={mutatingKey !== null}>
              Anuluj
            </AlertDialogCancel>
            <AlertDialogAction
              disabled={mutatingKey !== null}
              onClick={(event) => {
                event.preventDefault()
                void handleConfirm()
              }}
            >
              {confirmation?.action ?? 'Włącz'}
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </section>
  )
}
