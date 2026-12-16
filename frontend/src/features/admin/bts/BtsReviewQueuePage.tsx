import { useEffect, useRef, useState, type FormEvent, type ReactNode } from 'react'
import { Link } from 'react-router-dom'
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { toast } from 'sonner'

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
import { Card, CardContent } from '@/components/ui/card'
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
  BTS_OPENCELLID_ATTRIBUTION,
  BTS_UKE_ATTRIBUTION,
  BTS_UKE_LICENSE,
} from '@/features/bts/bts'
import { ApiError, apiFetch } from '@/lib/api'
import { apiErrorMessage } from '@/lib/apiErrors'
import { EMPTY_VALUE, formatDateTime } from '@/lib/format'
import { isKnownLabel, labelOf } from '@/lib/labels'
import type {
  BtsAmbiguousCandidate,
  BtsAmbiguousCell,
  BtsMatchOverride,
  BtsMatchOverrideCreateInput,
  BtsMatchOverridesResponse,
  BtsAmbiguousResponse,
  BtsOverrideAction,
} from '@/types/api'

import { AdminEnumBadge, RawCode } from '../adminLabels'
import {
  isBtsMatcherNotRun,
  isBtsSourceGated,
  isOpenCellIdSourceGated,
  useBtsOverview,
} from './btsOverview'

export const BTS_REVIEW_QUEUE_QUERY_KEY = ['admin-bts-review-queue'] as const
export const BTS_ACTIVE_OVERRIDES_QUERY_KEY = [
  'admin-bts-match-overrides',
] as const

const AMBIGUOUS_URI = '/api/v1/admin/bts/ambiguous'
const OVERRIDES_URI = '/api/v1/admin/bts/overrides'
const MAX_REASON_CHARS = 500

function operatorLabel(key: string): string {
  return labelOf('btsOperator', key)
}

/** Ambiguous cells plus their candidate UKE sites for the admin queue. */
export function useAmbiguousCells() {
  return useQuery<BtsAmbiguousResponse>({
    queryKey: BTS_REVIEW_QUEUE_QUERY_KEY,
    queryFn: ({ signal }) =>
      apiFetch<BtsAmbiguousResponse>(AMBIGUOUS_URI, { signal }),
  })
}

/**
 * Every active override, including the ones the matcher already applied and
 * whose cell therefore left the ambiguous queue. This is the only place an
 * applied override can still be reviewed and revoked.
 */
export function useActiveOverrides() {
  return useQuery<BtsMatchOverridesResponse>({
    queryKey: BTS_ACTIVE_OVERRIDES_QUERY_KEY,
    queryFn: ({ signal }) =>
      apiFetch<BtsMatchOverridesResponse>(OVERRIDES_URI, { signal }),
  })
}

export function useCreateOverride() {
  const queryClient = useQueryClient()

  return useMutation<BtsMatchOverride, ApiError, BtsMatchOverrideCreateInput>({
    mutationFn: (input) =>
      apiFetch<BtsMatchOverride>(OVERRIDES_URI, { method: 'POST', body: input }),
    onSuccess: () => {
      void queryClient.invalidateQueries({
        queryKey: BTS_REVIEW_QUEUE_QUERY_KEY,
      })
      void queryClient.invalidateQueries({
        queryKey: BTS_ACTIVE_OVERRIDES_QUERY_KEY,
      })
    },
  })
}

export function useRevokeOverride() {
  const queryClient = useQueryClient()

  return useMutation<void, ApiError, { id: number }>({
    mutationFn: ({ id }) =>
      apiFetch<void>(`${OVERRIDES_URI}/${id}`, { method: 'DELETE' }),
    onSuccess: () => {
      void queryClient.invalidateQueries({
        queryKey: BTS_REVIEW_QUEUE_QUERY_KEY,
      })
      void queryClient.invalidateQueries({
        queryKey: BTS_ACTIVE_OVERRIDES_QUERY_KEY,
      })
    },
  })
}

interface PendingDecision {
  cell: BtsAmbiguousCell
  action: BtsOverrideAction
  target: BtsAmbiguousCandidate | null
}

/** A required, short justification for a MATCH/LEAVE decision. */
function DecisionDialog({
  decision,
  onOpenChange,
}: {
  decision: PendingDecision | null
  onOpenChange: (open: boolean) => void
}) {
  const createOverride = useCreateOverride()
  const [reason, setReason] = useState('')
  const [reasonError, setReasonError] = useState<string | null>(null)
  const [error, setError] = useState<string | null>(null)
  const [previousSync, setPreviousSync] = useState<PendingDecision | null>(null)

  const reasonRef = useRef<HTMLInputElement>(null)
  const errorRef = useRef<HTMLParagraphElement>(null)

  if (previousSync !== decision) {
    setPreviousSync(decision)
    setReason('')
    setReasonError(null)
    setError(null)
  }

  useEffect(() => {
    if (!error) {
      return
    }

    errorRef.current?.focus()
  }, [error])

  const open = decision !== null
  const isMatch = decision?.action === 'MATCH'

  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()
    if (!decision) {
      return
    }

    setError(null)
    setReasonError(null)

    if (isMatch && !decision.target) {
      setError('Wybierz BTS, z którym chcesz połączyć komórkę.')
      return
    }

    const trimmed = reason.trim()
    if (!trimmed) {
      setReasonError('Podaj krótkie uzasadnienie.')
      reasonRef.current?.focus()
      return
    }
    if (trimmed.length > MAX_REASON_CHARS) {
      setReasonError(
        `Uzasadnienie może mieć najwyżej ${MAX_REASON_CHARS} znaków.`,
      )
      reasonRef.current?.focus()
      return
    }

    setReasonError(null)
    setError(null)
    try {
      await createOverride.mutateAsync({
        cell_site_id: decision.cell.cell_site_id,
        action: decision.action,
        ...(isMatch && decision.target
          ? { target_site_key: decision.target.site_key }
          : {}),
        reason: trimmed,
      })
      toast.success(
        isMatch
          ? 'Komórka OpenCelliD została połączona z wybranym BTS.'
          : 'Komórka zostanie pozostawiona jako OpenCelliD.',
      )
      onOpenChange(false)
    } catch (submitError) {
      setError(
        apiErrorMessage(
          submitError,
          isMatch
            ? 'Nie udało się zapisać połączenia.'
            : 'Nie udało się zapisać decyzji.',
        ),
      )
    }
  }

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent data-testid="bts-decision-dialog">
        <DialogHeader>
          <DialogTitle>Potwierdź decyzję</DialogTitle>
          <DialogDescription>
            {isMatch && decision?.target
              ? 'Połącz komórkę OpenCelliD z wybranym BTS. Decyzja zostanie zastosowana przy następnym uruchomieniu dopasowywania BTS (co godzinę).'
              : 'Pozostaw komórkę OpenCelliD jako nieprzypisaną. Decyzja zostanie zastosowana przy następnym uruchomieniu dopasowywania BTS (co godzinę).'}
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
          {decision ? (
            <div
              data-testid="decision-summary"
              className="flex min-w-0 flex-col gap-1 rounded-lg border border-border bg-muted/30 p-3 text-sm"
            >
              <p className="min-w-0 break-words">
                Komórka OpenCelliD:{' '}
                <RawCode>#{decision.cell.cell_site_id}</RawCode>
              </p>
              {isMatch && decision.target ? (
                <>
                  <p className="min-w-0 break-words">
                    BTS:{' '}
                    <span className="font-medium">
                      {operatorLabel(decision.target.operator_key)}
                    </span>{' '}
                    · {decision.target.distance_m} m
                  </p>
                  <p className="min-w-0 break-words text-xs text-muted-foreground">
                    Identyfikator BTS:{' '}
                    <RawCode>{decision.target.site_key}</RawCode>
                  </p>
                </>
              ) : (
                <p className="min-w-0 break-words">
                  Decyzja: pozostaw jako OpenCelliD
                </p>
              )}
            </div>
          ) : null}

          <Field
            id="override-reason"
            label="Uzasadnienie (wymagane)"
            error={reasonError ?? undefined}
          >
            {({ id, ...controlProps }) => (
              <Input
                ref={reasonRef}
                {...controlProps}
                id={id}
                value={reason}
                onChange={(event) => {
                  setReason(event.target.value)
                  if (reasonError) {
                    setReasonError(null)
                  }
                  if (error) {
                    setError(null)
                  }
                }}
                maxLength={MAX_REASON_CHARS + 20}
                autoComplete="off"
                disabled={createOverride.isPending}
              />
            )}
          </Field>

          <DialogFooter>
            <Button
              type="button"
              variant="outline"
              disabled={createOverride.isPending}
              onClick={() => onOpenChange(false)}
            >
              Anuluj
            </Button>
            <Button type="submit" disabled={createOverride.isPending}>
              {isMatch ? 'Połącz z tym BTS' : 'Zostaw jako OpenCelliD'}
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  )
}

function cellIdentity(cell: BtsAmbiguousCell): string {
  const mnc = cell.mnc === null ? '—' : String(cell.mnc)
  const lac = cell.lac === null ? '—' : String(cell.lac)
  const cid = cell.cid === null ? '—' : String(cell.cid)
  return `MCC ${cell.mcc} · MNC ${mnc} · LAC ${lac} · CID ${cid}`
}

function CandidateCard({
  candidate,
  onMatch,
}: {
  candidate: BtsAmbiguousCandidate
  onMatch: (candidate: BtsAmbiguousCandidate) => void
}) {
  const operatorKnown = isKnownLabel('btsOperator', candidate.operator_key)

  return (
    <li
      data-testid="ambiguous-candidate"
      className="flex min-w-0 flex-col gap-2 rounded-lg border border-border bg-card p-3"
    >
      <div className="flex min-w-0 flex-wrap items-center gap-x-3 gap-y-1">
        <span className="min-w-0 font-medium break-words">
          {operatorLabel(candidate.operator_key)}
        </span>
        {!operatorKnown ? (
          <span className="inline-flex min-w-0 flex-wrap items-baseline gap-1 text-xs text-muted-foreground">
            <span>Kod operatora:</span>
            <RawCode>{candidate.operator_key}</RawCode>
          </span>
        ) : null}
        <StatusBadge tone="info">{candidate.distance_m} m</StatusBadge>
        {candidate.network_types.length > 0 ? (
          candidate.network_types.map((tech, index) => (
            <AdminEnumBadge
              key={`${tech}-${index}`}
              group="btsNetworkType"
              value={tech}
            />
          ))
        ) : (
          <span className="text-muted-foreground">{EMPTY_VALUE}</span>
        )}
      </div>

      <dl className="flex min-w-0 flex-col gap-1 text-xs text-muted-foreground">
        <div className="flex min-w-0 flex-wrap items-baseline gap-1">
          <dt>Identyfikator BTS:</dt>
          <dd className="min-w-0">
            <RawCode>{candidate.site_key}</RawCode>
          </dd>
        </div>
        {candidate.permit_number ? (
          <div className="flex min-w-0 flex-wrap items-baseline gap-1">
            <dt>Pozwolenie UKE:</dt>
            <dd className="min-w-0">
              <RawCode>{candidate.permit_number}</RawCode>
            </dd>
          </div>
        ) : null}
        {candidate.site_ref ? (
          <div className="flex min-w-0 flex-wrap items-baseline gap-1">
            <dt>Oznaczenie UKE:</dt>
            <dd className="min-w-0">
              <RawCode>{candidate.site_ref}</RawCode>
            </dd>
          </div>
        ) : null}
      </dl>

      <div className="flex min-w-0 flex-wrap gap-2">
        <Button
          type="button"
          variant="default"
          size="sm"
          aria-label={`Połącz z tym BTS: ${operatorLabel(candidate.operator_key)}, ${candidate.distance_m} m`}
          onClick={() => onMatch(candidate)}
        >
          Połącz z tym BTS
        </Button>
        <Button asChild variant="ghost" size="sm">
          <Link to={`/map?bts=${encodeURIComponent(candidate.site_key)}`}>
            Zobacz na mapie
          </Link>
        </Button>
      </div>
    </li>
  )
}

function ActiveOverride({
  cell,
  override,
  onRevoke,
}: {
  cell: BtsAmbiguousCell
  override: BtsMatchOverride
  onRevoke: (override: BtsMatchOverride) => void
}) {
  const isMatch = override.action === 'MATCH'
  return (
    <div
      data-testid="active-override"
      className="flex min-w-0 flex-col gap-2 rounded-lg border border-border bg-muted/40 p-3"
    >
      <div className="flex min-w-0 flex-wrap items-center gap-2">
        <StatusBadge tone="info">Aktywne nadpisanie</StatusBadge>
        <span className="min-w-0 text-sm break-words">
          {isMatch ? 'Połącz z BTS' : 'Zostaw jako OpenCelliD'}
        </span>
      </div>
      {isMatch && override.target_site_key ? (
        <p className="min-w-0 text-xs text-muted-foreground">
          Identyfikator BTS:{' '}
          <RawCode>{override.target_site_key}</RawCode>
        </p>
      ) : null}
      <p className="min-w-0 text-sm break-words text-muted-foreground">
        Uzasadnienie: {override.reason}
      </p>
      <p className="text-xs text-muted-foreground">
        {formatDateTime(override.created_at)}
      </p>
      <div>
        <Button
          type="button"
          variant="outline"
          size="sm"
          aria-label={`Cofnij nadpisanie komórki ${cell.cell_site_id}`}
          onClick={() => onRevoke(override)}
        >
          Cofnij nadpisanie
        </Button>
      </div>
    </div>
  )
}

function QueueNotice({
  testId,
  title,
  description,
  children,
  alert = false,
}: {
  testId: string
  title: string
  description: string
  children?: ReactNode
  alert?: boolean
}) {
  return (
    <div
      data-testid={testId}
      role={alert ? 'alert' : undefined}
      className="flex min-w-0 flex-col gap-2"
    >
      <EmptyState
        role={alert ? 'none' : 'status'}
        title={title}
        description={description}
        action={
          <Button asChild variant="outline" size="sm">
            <Link to="/admin/bts">Przejdź do przeglądu BTS</Link>
          </Button>
        }
      />
      {children}
    </div>
  )
}

function ActiveOverridesSection({
  overrides,
  hasData,
  isPending,
  isError,
  error,
  onRetry,
  onRevoke,
}: {
  overrides: BtsMatchOverride[]
  hasData: boolean
  isPending: boolean
  isError: boolean
  error: unknown
  onRetry: () => void | Promise<unknown>
  onRevoke: (override: BtsMatchOverride) => void
}) {
  const queryError = isError && !hasData
  const queryPending = isPending && !hasData
  const queryEmpty =
    !isPending && !queryError && !isError && overrides.length === 0

  return (
    <section
      data-testid="active-overrides-section"
      aria-labelledby="admin-bts-active-overrides-title"
      className="flex min-w-0 flex-col gap-2"
    >
      <div className="flex min-w-0 flex-col gap-1">
        <h2
          id="admin-bts-active-overrides-title"
          className="text-base font-semibold"
        >
          Aktywne nadpisania
        </h2>
        <p className="max-w-3xl text-sm text-muted-foreground break-words">
          Wszystkie decyzje, które dopasowywanie BTS zastosuje lub już
          zastosowało. Po zastosowaniu komórka znika z kolejki, ale nadpisanie
          nadal można cofnąć tutaj.
        </p>
      </div>

      <QueryState
        isPending={queryPending}
        isError={queryError}
        error={error}
        onRetry={onRetry}
        errorFallback="Nie udało się pobrać aktywnych nadpisań BTS."
        isEmpty={queryEmpty}
        loading={<LoadingState variant="table" />}
        empty={<EmptyState title="Brak aktywnych nadpisań BTS." />}
      >
        {isError ? (
          <ErrorState
            message="Nie udało się odświeżyć aktywnych nadpisań BTS. Pokazuję ostatnie znane dane."
            onRetry={onRetry}
          />
        ) : null}
        {overrides.length > 0 ? (
          <ul className="flex min-w-0 flex-col gap-2">
            {overrides.map((override) => (
              <li
                key={override.id}
                data-testid="active-overrides-row"
                className="flex min-w-0 flex-col gap-2 rounded-lg border border-border bg-card p-3"
              >
                <div className="flex min-w-0 flex-wrap items-center gap-x-3 gap-y-1">
                  <StatusBadge
                    tone={override.action === 'MATCH' ? 'info' : 'neutral'}
                  >
                    {override.action === 'MATCH' ? 'Połącz' : 'OpenCelliD'}
                  </StatusBadge>
                  <span className="text-sm font-medium">
                    Komórka {override.cell_site_id}
                  </span>
                  {override.action === 'MATCH' &&
                  override.target_site_key ? (
                    <RawCode>{override.target_site_key}</RawCode>
                  ) : null}
                  <span className="text-xs text-muted-foreground">
                    {formatDateTime(override.created_at)}
                  </span>
                </div>
                <p className="min-w-0 text-sm break-words text-muted-foreground">
                  Uzasadnienie: {override.reason}
                </p>
                <div>
                  <Button
                    type="button"
                    variant="outline"
                    size="sm"
                    aria-label={`Cofnij nadpisanie BTS ${override.id}`}
                    onClick={() => onRevoke(override)}
                  >
                    Cofnij nadpisanie
                  </Button>
                </div>
              </li>
            ))}
          </ul>
        ) : null}
      </QueryState>
    </section>
  )
}

function CellCard({
  cell,
  onDecision,
  onRevoke,
}: {
  cell: BtsAmbiguousCell
  onDecision: (decision: PendingDecision) => void
  onRevoke: (override: BtsMatchOverride) => void
}) {
  return (
    <li data-testid="ambiguous-cell-row" className="min-w-0">
      <Card className="gap-3 py-4">
        <CardContent className="flex min-w-0 flex-col gap-3 px-4">
          <div className="flex min-w-0 flex-col gap-1.5">
            <div className="flex min-w-0 flex-wrap items-center gap-x-3 gap-y-1">
              <h3 className="min-w-0 text-base font-semibold break-words">
                Komórka {cell.cell_site_id}
              </h3>
              <StatusBadge tone="warning">
                {labelOf('btsMatch', 'AMBIGUOUS')}
              </StatusBadge>
              <AdminEnumBadge group="btsNetworkType" value={cell.radio} />
              {cell.samples !== null ? (
                <span className="text-sm text-muted-foreground">
                  próbki: {cell.samples}
                </span>
              ) : null}
              {cell.range_m !== null ? (
                <span className="text-sm text-muted-foreground">
                  zasięg: {cell.range_m} m
                </span>
              ) : null}
            </div>
            <p className="min-w-0 text-xs text-muted-foreground">
              <RawCode>{cellIdentity(cell)}</RawCode>
            </p>
          </div>

          {cell.active_override ? (
            <>
              <ActiveOverride
                cell={cell}
                override={cell.active_override}
                onRevoke={onRevoke}
              />
              <p className="text-sm text-muted-foreground">
                Najpierw cofnij aktywne nadpisanie, aby podjąć nową decyzję.
              </p>
            </>
          ) : null}

          {!cell.active_override && cell.candidates.length > 0 ? (
            <>
              <p className="text-sm text-muted-foreground">
                Kandydaci UKE w promieniu dopasowywania:
              </p>
              <ul className="flex min-w-0 flex-col gap-2">
                {cell.candidates.map((candidate) => (
                  <CandidateCard
                    key={candidate.site_key}
                    candidate={candidate}
                    onMatch={(target) =>
                      onDecision({ cell, action: 'MATCH', target })
                    }
                  />
                ))}
              </ul>
            </>
          ) : null}

          {!cell.active_override && cell.candidates.length === 0 ? (
            <p className="text-sm text-muted-foreground">
              Brak kompatybilnych kandydatów UKE w promieniu dopasowywania.
            </p>
          ) : null}

          <div className="flex min-w-0 flex-wrap gap-2">
            {!cell.active_override ? (
              <Button
                type="button"
                variant="outline"
                size="sm"
                aria-label={`Zostaw jako OpenCelliD (komórka ${cell.cell_site_id})`}
                onClick={() =>
                  onDecision({ cell, action: 'LEAVE_CELL_ONLY', target: null })
                }
              >
                Zostaw jako OpenCelliD
              </Button>
            ) : null}
            <Button asChild variant="ghost" size="sm">
              <Link
                to={`/map?bts=${encodeURIComponent(`cell:${cell.cell_site_id}`)}`}
              >
                Zobacz komórkę na mapie
              </Link>
            </Button>
          </div>
        </CardContent>
      </Card>
    </li>
  )
}

export function BtsReviewQueuePage() {
  const { data, isPending, isError, error, refetch } = useAmbiguousCells()
  const overview = useBtsOverview()
  const {
    data: overridesData,
    isPending: overridesPending,
    isError: overridesError,
    error: overridesQueryError,
    refetch: refetchOverrides,
  } = useActiveOverrides()
  const revokeOverride = useRevokeOverride()

  const cells = data?.cells ?? []
  const activeOverrides = overridesData?.overrides ?? []
  const sourceGated =
    overview.data !== undefined && isBtsSourceGated(overview.data.source)
  const opencellidGated =
    overview.data !== undefined &&
    isOpenCellIdSourceGated(overview.data.opencellid_source)
  const matcherNotRun =
    overview.data !== undefined &&
    !sourceGated &&
    !opencellidGated &&
    isBtsMatcherNotRun(overview.data.worker)
  const matcherFailed =
    overview.data !== undefined &&
    !sourceGated &&
    !opencellidGated &&
    !matcherNotRun &&
    (overview.data.worker.status === 'FAILED' ||
      overview.data.worker.last_error !== null)
  const [decision, setDecision] = useState<PendingDecision | null>(null)
  const [revokeTarget, setRevokeTarget] = useState<BtsMatchOverride | null>(null)
  const [revokeError, setRevokeError] = useState<string | null>(null)

  async function confirmRevoke() {
    if (!revokeTarget) {
      return
    }

    setRevokeError(null)
    try {
      await revokeOverride.mutateAsync({ id: revokeTarget.id })
      toast.success('Nadpisanie zostało cofnięte.')
      setRevokeTarget(null)
    } catch (revokeFailure) {
      setRevokeError(
        apiErrorMessage(
          revokeFailure,
          'Nie udało się cofnąć nadpisania.',
        ),
      )
    }
  }

  const queryPending = isPending && !data
  const queryError = isError && cells.length === 0

  function renderQueueStatus() {
    if (overview.isPending) {
      return <LoadingState variant="inline" />
    }

    if (sourceGated) {
      return (
        <QueueNotice
          testId="bts-review-queue-gated"
          title="Kolejka jest ukryta"
          description="Źródło dopasowania BTS jest wyłączone albo jego licencja nie jest zatwierdzona — kolejka jest ukryta, dopóki źródło nie zostanie włączone i zatwierdzone."
        />
      )
    }

    if (opencellidGated) {
      return (
        <QueueNotice
          testId="bts-review-queue-opencellid-gated"
          title="Kolejka jest ukryta"
          description="Źródło OpenCelliD jest wyłączone lub jego licencja nie jest zatwierdzona — kolejka jest ukryta, dopóki źródło nie zostanie włączone i zatwierdzone."
        />
      )
    }

    if (matcherNotRun) {
      return (
        <QueueNotice
          testId="bts-review-queue-not-run"
          title="Dopasowywanie BTS nie zostało jeszcze uruchomione"
          description="Dopasowywanie BTS jest wyłączone albo nie wykonało jeszcze żadnego przebiegu — kolejka pojawi się po pierwszym uruchomieniu dopasowywania."
        />
      )
    }

    if (matcherFailed) {
      return (
        <QueueNotice
          testId="bts-review-queue-matcher-failed"
          alert
          title="Ostatni przebieg dopasowywania BTS zakończył się niepowodzeniem"
          description="Kolejka może być nieaktualna. Sprawdź szczegóły błędu i odśwież stan po następnym przebiegu dopasowywania."
        >
          {overview.data?.worker.last_error ? (
            <details className="min-w-0 rounded-lg border border-destructive/30 bg-destructive/5 p-3">
              <summary className="pointer-coarse:min-h-11 cursor-pointer text-sm font-medium text-destructive">
                Szczegóły błędu
              </summary>
              <p className="mt-2 min-w-0 text-xs break-words text-muted-foreground">
                {overview.data.worker.last_error}
              </p>
            </details>
          ) : null}
        </QueueNotice>
      )
    }

    if (overview.isError) {
      return (
        <div data-testid="bts-review-queue-overview-error" className="min-w-0">
          <ErrorState
            message={
              <div className="flex min-w-0 flex-col gap-1">
                <p>
                  Nie można ustalić stanu źródła BTS — spróbuj ponownie, aby
                  sprawdzić, czy kolejka jest rzeczywiście pusta.
                </p>
                <p className="break-words">
                  {apiErrorMessage(
                    overview.error,
                    'Nie udało się pobrać przeglądu BTS.',
                  )}
                </p>
              </div>
            }
            onRetry={() => overview.refetch({ throwOnError: true })}
          />
        </div>
      )
    }

    return (
      <EmptyState
        title="Brak niejednoznacznych komórek"
        description="Dopasowywanie BTS połączyło wszystko albo kolejka jest już rozpatrzona."
      />
    )
  }

  return (
    <section
      data-testid="admin-bts-review-queue-page"
      aria-label="Kolejka BTS (niejednoznaczne komórki)"
      className="@container flex min-w-0 flex-col gap-4"
    >
      <PageHeader
        title="Kolejka BTS (niejednoznaczne komórki)"
        description="Komórki OpenCelliD, których nie udało się automatycznie dopasować (wymagają weryfikacji). Połącz komórkę z wybranym BTS UKE albo pozostaw ją jako OpenCelliD. Decyzja zostanie zastosowana przy następnym uruchomieniu dopasowywania BTS (co godzinę)."
      />

      <div className="flex min-w-0 flex-col gap-1">
        <p
          data-testid="bts-review-queue-uke-attribution"
          className="max-w-3xl text-xs break-words text-muted-foreground"
        >
          {`UKE — ${BTS_UKE_LICENSE} (${BTS_UKE_ATTRIBUTION})`}
        </p>
        <p
          data-testid="bts-review-queue-opencellid-attribution"
          className="max-w-3xl text-xs break-words text-muted-foreground"
        >
          {BTS_OPENCELLID_ATTRIBUTION}
        </p>
      </div>

      <section
        aria-labelledby="admin-bts-queue-title"
        className="flex min-w-0 flex-col gap-2"
      >
        <h2
          id="admin-bts-queue-title"
          className="text-base font-semibold"
        >
          Do weryfikacji
        </h2>

        <QueryState
          isPending={queryPending}
          isError={queryError}
          error={error}
          onRetry={() => refetch({ throwOnError: true })}
          errorFallback="Nie udało się pobrać kolejki BTS."
          loading={<LoadingState variant="cards" />}
        >
          <div className="flex min-w-0 flex-col gap-3">
            {isError ? (
              <ErrorState
                message={apiErrorMessage(
                  error,
                  'Nie udało się odświeżyć kolejki BTS. Pokazuję ostatnie znane dane.',
                )}
                onRetry={() => refetch({ throwOnError: true })}
              />
            ) : null}

            {cells.length > 0 ? (
              <ul className="flex min-w-0 flex-col gap-3">
                {cells.map((cell) => (
                  <CellCard
                    key={cell.cell_site_id}
                    cell={cell}
                    onDecision={setDecision}
                    onRevoke={(override) => {
                      setRevokeError(null)
                      setRevokeTarget(override)
                    }}
                  />
                ))}
              </ul>
            ) : !isError ? (
              renderQueueStatus()
            ) : null}
          </div>
        </QueryState>
      </section>

      <ActiveOverridesSection
        overrides={activeOverrides}
        hasData={overridesData !== undefined}
        isPending={overridesPending}
        isError={overridesError}
        error={overridesQueryError}
        onRetry={() => refetchOverrides({ throwOnError: true })}
        onRevoke={(override) => {
          setRevokeError(null)
          setRevokeTarget(override)
        }}
      />

      <DecisionDialog
        decision={decision}
        onOpenChange={(open) => {
          if (!open) {
            setDecision(null)
          }
        }}
      />

      <AlertDialog
        open={revokeTarget !== null}
        onOpenChange={(open) => {
          if (!open) {
            setRevokeTarget(null)
            setRevokeError(null)
          }
        }}
      >
        <AlertDialogContent data-testid="bts-revoke-confirm">
          <AlertDialogHeader>
            <AlertDialogTitle>Cofnij nadpisanie</AlertDialogTitle>
            <AlertDialogDescription>
              {revokeTarget
                ? `Cofnąć nadpisanie decyzji dla komórki ${revokeTarget.cell_site_id}? Następny przebieg dopasowywania BTS wróci do automatycznego dopasowania.`
                : 'Tej operacji nie można cofnąć.'}
            </AlertDialogDescription>
          </AlertDialogHeader>

          {revokeError ? (
            <p
              role="alert"
              className="rounded-lg border border-destructive/40 p-2 text-sm break-words text-destructive"
            >
              {revokeError}
            </p>
          ) : null}

          <AlertDialogFooter>
            <AlertDialogCancel
              disabled={revokeOverride.isPending}
              onClick={() => {
                setRevokeTarget(null)
                setRevokeError(null)
              }}
            >
              Anuluj
            </AlertDialogCancel>
            <AlertDialogAction
              variant="destructive"
              disabled={revokeOverride.isPending}
              onClick={(event) => {
                event.preventDefault()
                void confirmRevoke()
              }}
            >
              Cofnij nadpisanie
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </section>
  )
}
