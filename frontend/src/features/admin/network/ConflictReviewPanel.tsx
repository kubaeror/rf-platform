import { useState } from 'react'
import { toast } from 'sonner'

import { EmptyState } from '@/components/data/empty-state'
import { ErrorState } from '@/components/data/error-state'
import { LoadingState } from '@/components/data/loading-state'
import { QueryState } from '@/components/data/query-state'
import { StatusBadge } from '@/components/data/status-badge'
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
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from '@/components/ui/select'
import {
  facilityTypeLabel,
  networkLocationPrecisionLabel,
} from '@/features/network/network'
import { apiErrorMessage } from '@/lib/apiErrors'
import { EMPTY_VALUE, formatDistanceMeters } from '@/lib/format'
import type {
  NetworkConflictCandidate,
  NetworkConflictEntity,
  NetworkCurationAction,
  NetworkCurationCreateRequest,
  NetworkCurationEntityType,
} from '@/types/api'

import {
  adminRouteTypeLabel,
  conflictEntityStatusLabel,
  conflictReasonLabel,
  curationEntityTypeLabel,
} from './networkAdminLabels'
import {
  useCreateNetworkCuration,
  useNetworkAdminConflicts,
} from './useNetworkAdmin'

const ACTION_BUTTON_LABELS: Record<NetworkCurationAction, string> = {
  MERGE: 'Scal',
  SUPPRESS: 'Ukryj',
  APPROXIMATE: 'Przybliż',
  DISMISS_CONFLICT: 'Odrzuć',
}

const ACTION_DIALOG_TITLES: Record<NetworkCurationAction, string> = {
  MERGE: 'Scal duplikaty',
  SUPPRESS: 'Ukryj encję',
  APPROXIMATE: 'Przybliż lokalizację',
  DISMISS_CONFLICT: 'Odrzuć konflikt',
}

const ACTION_DIALOG_DESCRIPTIONS: Record<NetworkCurationAction, string> = {
  MERGE:
    'Wskaż encję źródłową i encję docelową. Encja źródłowa zostanie ukryta, a publiczne odpowiedzi wskażą cel scalenia.',
  SUPPRESS:
    'Ukrycie encji usuwa ją z publicznych list, szczegółów, kafelków i eksportów.',
  APPROXIMATE:
    'Przybliżenie ukrywa dokładną lokalizację i pozostawia wyłącznie przybliżoną precyzję.',
  DISMISS_CONFLICT:
    'Odrzucenie oznacza ten deterministyczny kandydat konfliktu jako rozstrzygnięty w kolejce przeglądu.',
}

const ACTION_ORDER: readonly NetworkCurationAction[] = [
  'MERGE',
  'SUPPRESS',
  'APPROXIMATE',
  'DISMISS_CONFLICT',
]

function truncateKey(value: string): string {
  return value.length > 16 ? `${value.slice(0, 16)}…` : value
}

function entityLabel(entity: NetworkConflictEntity): string {
  return `${entity.name} (#${entity.id}, ${entity.source_key ?? EMPTY_VALUE})`
}

function entityDetails(entity: NetworkConflictEntity): string {
  const parts = [
    entity.country_code ? `Kraj: ${entity.country_code}` : null,
    entity.city_name ? `Miasto: ${entity.city_name}` : null,
    entity.location_precision
      ? `Precyzja: ${networkLocationPrecisionLabel(entity.location_precision)}`
      : null,
    entity.status
      ? `Status: ${conflictEntityStatusLabel(entity.entity_type, entity.status)}`
      : null,
    entity.source_key ? `Źródło: ${entity.source_key}` : null,
    entity.facility_type
      ? `Typ: ${facilityTypeLabel(entity.facility_type)}`
      : null,
    entity.route_type
      ? `Typ: ${adminRouteTypeLabel(entity.route_type)}`
      : null,
    entity.distance_m !== null
      ? `Odległość: ${formatDistanceMeters(entity.distance_m)}`
      : null,
  ].filter((part): part is string => part !== null)
  return parts.join(' · ')
}

function CurationDialog({
  candidate,
  action,
  onClose,
}: {
  candidate: NetworkConflictCandidate
  action: NetworkCurationAction
  onClose: () => void
}) {
  const createCuration = useCreateNetworkCuration()
  const firstEntity = candidate.entities[0] ?? null
  const [sourceId, setSourceId] = useState<number | null>(
    firstEntity?.id ?? null,
  )
  const [targetId, setTargetId] = useState<number | null>(
    candidate.entities.find((entity) => entity.id !== firstEntity?.id)?.id ??
      null,
  )
  const [reason, setReason] = useState('')
  const [reasonTouched, setReasonTouched] = useState(false)
  const [confirmed, setConfirmed] = useState(false)
  const [submitError, setSubmitError] = useState<string | null>(null)

  const isMerge = action === 'MERGE'
  const needsEntity = action !== 'DISMISS_CONFLICT'
  const needsConfirmation =
    action === 'SUPPRESS' || action === 'APPROXIMATE'
  const trimmedReason = reason.trim()
  const reasonLength = [...reason].length
  const trimmedReasonLength = [...trimmedReason].length
  const reasonInvalid =
    trimmedReasonLength === 0 || trimmedReasonLength > 500
  const missingEntity =
    needsEntity && (sourceId === null || (isMerge && targetId === null))
  const invalidMergeTarget =
    isMerge && sourceId !== null && targetId !== null && sourceId === targetId
  const needsConfirmUnchecked = needsConfirmation && !confirmed
  const pending = createCuration.isPending
  const canSubmit =
    !pending &&
    !reasonInvalid &&
    !missingEntity &&
    !invalidMergeTarget &&
    !needsConfirmUnchecked

  const targetOptions = candidate.entities.filter(
    (entity) => entity.id !== sourceId,
  )

  async function handleSubmit() {
    if (!canSubmit) {
      return
    }
    const payload: NetworkCurationCreateRequest = {
      action,
      entity_type: candidate.entity_type as NetworkCurationEntityType,
      reason: trimmedReason,
    }
    if (action === 'MERGE') {
      payload.entity_id = sourceId as number
      payload.target_id = targetId as number
    } else if (action === 'SUPPRESS' || action === 'APPROXIMATE') {
      payload.entity_id = sourceId as number
    } else {
      payload.conflict_key = candidate.conflict_key
    }
    setSubmitError(null)
    try {
      await createCuration.mutateAsync(payload)
      toast.success('Zapisano regułę korekty.')
      onClose()
    } catch (caught) {
      const message = apiErrorMessage(
        caught,
        'Nie udało się zapisać reguły korekty.',
      )
      setSubmitError(message)
      toast.error(message)
    }
  }

  return (
    <Dialog
      open
      onOpenChange={(open) => {
        if (!open) {
          onClose()
        }
      }}
    >
      <DialogContent
        data-testid="curation-dialog"
        size="lg"
        className="min-w-0"
      >
        <DialogHeader>
          <DialogTitle>{ACTION_DIALOG_TITLES[action]}</DialogTitle>
          <DialogDescription>
            {ACTION_DIALOG_DESCRIPTIONS[action]}
          </DialogDescription>
        </DialogHeader>

        <div className="flex min-w-0 flex-col gap-3">
          <div className="min-w-0 rounded-lg border border-border bg-muted/30 px-3 py-2 text-xs break-words text-muted-foreground">
            <span className="font-medium text-foreground">
              {curationEntityTypeLabel(candidate.entity_type)}
            </span>
            {` · ${conflictReasonLabel(candidate.reason)} · klucz: `}
            <code title={candidate.conflict_key}>
              {truncateKey(candidate.conflict_key)}
            </code>
          </div>

          {needsEntity ? (
            <Field
              id="curation-source"
              label={isMerge ? 'Encja źródłowa' : 'Encja'}
              className="min-w-0"
            >
              {({ id, ...controlProps }) => (
                <Select
                  value={sourceId !== null ? String(sourceId) : ''}
                  onValueChange={(next) => {
                    const nextId = Number(next)
                    setSourceId(nextId)
                    if (isMerge && nextId === targetId) {
                      const fallback = candidate.entities.find(
                        (entity) => entity.id !== nextId,
                      )
                      setTargetId(fallback?.id ?? null)
                    }
                  }}
                >
                  <SelectTrigger
                    id={id}
                    {...controlProps}
                    aria-label={isMerge ? 'Encja źródłowa' : 'Encja'}
                    className="w-full min-w-0"
                  >
                    <SelectValue />
                  </SelectTrigger>
                  <SelectContent>
                    {candidate.entities.map((entity) => (
                      <SelectItem key={entity.id} value={String(entity.id)}>
                        {entityLabel(entity)}
                      </SelectItem>
                    ))}
                  </SelectContent>
                </Select>
              )}
            </Field>
          ) : null}

          {isMerge ? (
            <Field
              id="curation-target"
              label="Encja docelowa"
              className="min-w-0"
            >
              {({ id, ...controlProps }) => (
                <Select
                  value={targetId !== null ? String(targetId) : ''}
                  onValueChange={(next) => setTargetId(Number(next))}
                >
                  <SelectTrigger
                    id={id}
                    {...controlProps}
                    aria-label="Encja docelowa"
                    className="w-full min-w-0"
                  >
                    <SelectValue />
                  </SelectTrigger>
                  <SelectContent>
                    {targetOptions.map((entity) => (
                      <SelectItem key={entity.id} value={String(entity.id)}>
                        {entityLabel(entity)}
                      </SelectItem>
                    ))}
                  </SelectContent>
                </Select>
              )}
            </Field>
          ) : null}

          {action === 'DISMISS_CONFLICT' ? (
            <p className="min-w-0 text-xs break-words text-muted-foreground">
              Klucz konfliktu:{' '}
              <code className="break-all">{candidate.conflict_key}</code>
            </p>
          ) : (
            <p className="min-w-0 text-xs break-words text-muted-foreground">
              Wybrana encja źródłowa: {sourceId ?? EMPTY_VALUE}
              {isMerge ? ` · cel: ${targetId ?? EMPTY_VALUE}` : ''}
            </p>
          )}

          {needsConfirmation ? (
            <div className="flex min-w-0 flex-col gap-2">
              <div
                role="note"
                data-testid="curation-sensitivity-warning"
                className="min-w-0 rounded-lg border border-warning/40 bg-warning/10 px-3 py-2 text-xs break-words text-warning"
              >
                Uwaga: decyzja dotyczy wrażliwej infrastruktury krytycznej.
                Ukrycie lub przybliżenie może wpłynąć na bezpieczeństwo i
                analizy sieci — potwierdź świadomie.
              </div>
              <Checkbox
                id="curation-confirm"
                label="Potwierdzam decyzję dla wrażliwej infrastruktury krytycznej"
                checked={confirmed}
                onCheckedChange={setConfirmed}
                disabled={pending}
              />
            </div>
          ) : null}

          <Field
            id="curation-reason"
            label="Powód"
            required
            hint={`${reasonLength}/500 znaków`}
            error={
              reasonTouched && reasonInvalid
                ? 'Powód musi mieć od 1 do 500 znaków.'
                : undefined
            }
            className="min-w-0"
          >
            {({ id, ...controlProps }) => (
              <textarea
                id={id}
                {...controlProps}
                value={reason}
                rows={4}
                onChange={(event) => {
                  setReason(event.target.value)
                  setReasonTouched(true)
                  if (submitError) {
                    setSubmitError(null)
                  }
                }}
                className="pointer-coarse:min-h-28 w-full min-w-0 rounded-lg border border-input bg-transparent px-3 py-2 text-base outline-none transition-colors placeholder:text-muted-foreground focus-visible:border-ring focus-visible:ring-3 focus-visible:ring-ring/50 disabled:cursor-not-allowed disabled:opacity-50 aria-invalid:border-destructive aria-invalid:ring-3 aria-invalid:ring-destructive/20 md:text-sm dark:bg-input/30"
              />
            )}
          </Field>

          {submitError ? (
            <div
              role="alert"
              data-testid="curation-error"
              className="min-w-0 rounded-lg border border-destructive/40 bg-destructive/5 px-3 py-2 text-sm break-words text-destructive"
            >
              {submitError}
            </div>
          ) : null}
        </div>

        <DialogFooter className="flex-row flex-wrap justify-end gap-2">
          <Button
            type="button"
            variant="outline"
            onClick={onClose}
            disabled={pending}
          >
            Anuluj
          </Button>
          <Button
            type="button"
            onClick={() => {
              void handleSubmit()
            }}
            disabled={!canSubmit}
            aria-busy={pending || undefined}
          >
            Zapisz regułę
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  )
}

export function ConflictReviewPanel() {
  const { data, isPending, isError, error, refetch } =
    useNetworkAdminConflicts()
  const [dialog, setDialog] = useState<{
    candidate: NetworkConflictCandidate
    action: NetworkCurationAction
  } | null>(null)

  const candidates = data ?? []
  const queryPending = isPending && !data
  const queryError = isError && !data

  return (
    <section
      data-testid="network-admin-conflicts"
      aria-labelledby="network-admin-conflicts-heading"
      className="flex min-w-0 flex-col gap-4"
    >
      <h2
        id="network-admin-conflicts-heading"
        className="text-lg font-semibold tracking-tight text-foreground break-words"
      >
        Konflikty danych
      </h2>
      <p className="text-xs break-words text-muted-foreground">
        Deterministyczne kandydaty duplikatów (maks. 100). Akcje zapisują
        regułę korekty z wymaganym powodem; ukrycie, scalenie i przybliżenie
        wymagają szczególnej ostrożności dla infrastruktury krytycznej.
      </p>

      <QueryState
        isPending={queryPending}
        isError={queryError}
        error={error}
        onRetry={() => refetch({ throwOnError: true })}
        errorFallback="Nie udało się pobrać listy konfliktów."
        isEmpty={!queryPending && !queryError && candidates.length === 0}
        loading={<LoadingState variant="table" />}
        empty={
          <EmptyState
            title="Brak konfliktów do przeglądu"
            description="Wszystkie wykryte kandydaty duplikatów zostały rozstrzygnięte lub nie ma ich w aktywnych danych."
          />
        }
      >
        <div className="flex min-w-0 flex-col gap-3">
          {isError && data ? (
            <ErrorState
              message="Nie udało się odświeżyć listy konfliktów. Pokazuję ostatnie znane dane."
              onRetry={() => refetch({ throwOnError: true })}
            />
          ) : null}

          {candidates.length > 0 ? (
            <ul
              data-testid="conflict-candidate-list"
              className="flex min-w-0 flex-col gap-3"
            >
              {candidates.map((candidate) => (
                <li
                  key={candidate.conflict_key}
                  data-testid="conflict-candidate"
                  data-conflict-key={candidate.conflict_key}
                  className="min-w-0 rounded-xl border border-border bg-card p-4"
                >
                  <div className="flex min-w-0 flex-wrap items-start justify-between gap-3">
                    <div className="flex min-w-0 flex-1 basis-56 flex-col gap-1">
                      <div className="flex min-w-0 flex-wrap items-center gap-2">
                        <h3 className="text-sm font-semibold break-words">
                          {curationEntityTypeLabel(candidate.entity_type)}
                        </h3>
                        <StatusBadge tone="warning" className="break-words">
                          {conflictReasonLabel(candidate.reason)}
                        </StatusBadge>
                      </div>
                      <code
                        title={candidate.conflict_key}
                        className="text-xs break-all text-muted-foreground"
                      >
                        {truncateKey(candidate.conflict_key)}
                      </code>
                    </div>
                    <div className="flex min-w-0 flex-wrap items-center gap-2">
                      {ACTION_ORDER.map((action) => (
                        <Button
                          key={action}
                          type="button"
                          variant={
                            action === 'SUPPRESS' ? 'destructive' : 'outline'
                          }
                          size="sm"
                          onClick={() => setDialog({ candidate, action })}
                        >
                          {ACTION_BUTTON_LABELS[action]}
                        </Button>
                      ))}
                    </div>
                  </div>

                  <ul className="mt-3 flex min-w-0 flex-col gap-2">
                    {candidate.entities.map((entity) => (
                      <li
                        key={`${entity.entity_type}-${entity.id}`}
                        data-testid="conflict-entity"
                        className="flex min-w-0 flex-col gap-1 rounded-lg border border-border bg-muted/20 p-3 text-sm"
                      >
                        <div className="flex min-w-0 flex-wrap items-center gap-2">
                          <span className="font-medium break-words">
                            {entity.name}
                          </span>
                          <span className="text-xs text-muted-foreground">
                            {`#${entity.id}`}
                          </span>
                        </div>
                        <span className="text-xs break-words text-muted-foreground">
                          {entityDetails(entity) || EMPTY_VALUE}
                        </span>
                      </li>
                    ))}
                  </ul>
                </li>
              ))}
            </ul>
          ) : null}
        </div>
      </QueryState>

      {dialog ? (
        <CurationDialog
          key={`${dialog.candidate.conflict_key}-${dialog.action}`}
          candidate={dialog.candidate}
          action={dialog.action}
          onClose={() => setDialog(null)}
        />
      ) : null}
    </section>
  )
}
