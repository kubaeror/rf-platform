import { useState } from 'react'
import { Link } from 'react-router-dom'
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
import { Label } from '@/components/ui/label'
import { Input } from '@/components/ui/input'
import {
  BTS_OPENCELLID_ATTRIBUTION,
  BTS_UKE_ATTRIBUTION,
  BTS_UKE_LICENSE,
} from '@/features/bts/bts'
import { ApiError, apiFetch } from '@/lib/api'
import { formatDateTime } from '@/lib/format'
import type {
  BtsAmbiguousCandidate,
  BtsAmbiguousCell,
  BtsMatchOverride,
  BtsMatchOverrideCreateInput,
  BtsMatchOverridesResponse,
  BtsAmbiguousResponse,
  BtsOverrideAction,
} from '@/types/api'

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

const OPERATOR_LABELS: Record<string, string> = {
  plus: 'Plus',
  't-mobile': 'T-Mobile',
  orange: 'Orange',
  play: 'Play',
  unknown: 'Nieznany',
}

function operatorLabel(key: string): string {
  return OPERATOR_LABELS[key] ?? key
}

function errorMessage(error: unknown, fallback: string): string {
  return error instanceof ApiError ? error.message : fallback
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
  const [error, setError] = useState<string | null>(null)
  const [previousSync, setPreviousSync] = useState<PendingDecision | null>(null)

  if (previousSync !== decision) {
    setPreviousSync(decision)
    setReason('')
    setError(null)
  }

  const open = decision !== null
  const isMatch = decision?.action === 'MATCH'

  async function submit() {
    if (!decision) {
      return
    }

    const trimmed = reason.trim()
    if (!trimmed) {
      setError('Podaj krótkie uzasadnienie.')
      return
    }
    if (trimmed.length > MAX_REASON_CHARS) {
      setError(`Uzasadnienie może mieć najwyżej ${MAX_REASON_CHARS} znaków.`)
      return
    }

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
          ? 'Komórka została połączona z wybranym BTS.'
          : 'Komórka zostanie pozostawiona jako OpenCelliD.',
      )
      onOpenChange(false)
    } catch (submitError) {
      setError(
        errorMessage(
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
      <DialogContent>
        <DialogHeader>
          <DialogTitle>Potwierdź decyzję</DialogTitle>
          <DialogDescription>
            {isMatch && decision?.target
              ? `Połącz komórkę ${decision.cell.cell_site_id} z BTS ${decision.target.site_key} (${operatorLabel(decision.target.operator_key)}, ${decision.target.distance_m} m). Decyzja zostanie zastosowana przy następnym uruchomieniu matchera BTS (co godzinę).`
              : `Pozostaw komórkę ${decision?.cell.cell_site_id ?? ''} jako OpenCelliD. Decyzja zostanie zastosowana przy następnym uruchomieniu matchera BTS (co godzinę).`}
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

        <div className="flex flex-col gap-1.5">
          <Label htmlFor="override-reason">Uzasadnienie (wymagane)</Label>
          <Input
            id="override-reason"
            value={reason}
            onChange={(event) => setReason(event.target.value)}
            maxLength={MAX_REASON_CHARS + 20}
            autoComplete="off"
          />
        </div>

        <DialogFooter>
          <Button
            type="button"
            variant="outline"
            onClick={() => onOpenChange(false)}
          >
            Anuluj
          </Button>
          <Button
            type="button"
            disabled={createOverride.isPending}
            onClick={() => void submit()}
          >
            {isMatch ? 'Połącz z tym BTS' : 'Zostaw jako OpenCelliD'}
          </Button>
        </DialogFooter>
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
  cell,
  candidate,
  onMatch,
}: {
  cell: BtsAmbiguousCell
  candidate: BtsAmbiguousCandidate
  onMatch: (candidate: BtsAmbiguousCandidate) => void
}) {
  return (
    <li
      data-testid="ambiguous-candidate"
      className="flex flex-col gap-2 rounded-lg border border-border p-3"
    >
      <div className="flex flex-wrap items-center gap-x-3 gap-y-1">
        <span className="font-medium">
          {operatorLabel(candidate.operator_key)}
        </span>
        <code className="text-xs text-muted-foreground">
          {candidate.site_key}
        </code>
        <Badge variant="outline">{candidate.distance_m} m</Badge>
        {candidate.network_types.map((tech) => (
          <Badge key={tech} variant="secondary">
            {tech}
          </Badge>
        ))}
      </div>
      {(candidate.permit_number || candidate.site_ref) && (
        <p className="text-sm text-muted-foreground">
          {[candidate.permit_number, candidate.site_ref]
            .filter(Boolean)
            .join(' · ')}
        </p>
      )}
      <div className="flex flex-wrap gap-2">
        <Button
          type="button"
          variant="default"
          size="sm"
          aria-label={`Połącz z tym BTS: komórka ${cell.cell_site_id} z ${candidate.site_key}`}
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
      className="flex flex-wrap items-center gap-x-3 gap-y-1 rounded-lg border border-border bg-muted/40 p-3"
    >
      <Badge variant="secondary">Aktywne nadpisanie</Badge>
      <span className="text-sm">
        {isMatch ? (
          <>
            Połącz z <code>{override.target_site_key}</code>
          </>
        ) : (
          'Zostaw jako OpenCelliD'
        )}
      </span>
      <span className="text-sm text-muted-foreground">
        Uzasadnienie: {override.reason}
      </span>
      <span className="text-xs text-muted-foreground">
        {formatDateTime(override.created_at)}
      </span>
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
  )
}

function ActiveOverridesSection({
  overrides,
  isPending,
  isError,
  onRetry,
  onRevoke,
}: {
  overrides: BtsMatchOverride[]
  isPending: boolean
  isError: boolean
  onRetry: () => void
  onRevoke: (override: BtsMatchOverride) => void
}) {
  return (
    <section
      data-testid="active-overrides-section"
      aria-labelledby="admin-bts-active-overrides-title"
      className="flex flex-col gap-2"
    >
      <div className="flex flex-col gap-1">
        <h3
          id="admin-bts-active-overrides-title"
          className="text-base font-semibold"
        >
          Aktywne nadpisania
        </h3>
        <p className="max-w-3xl text-sm text-muted-foreground">
          Wszystkie decyzje, które matcher zastosuje lub już zastosował. Po
          zastosowaniu komórka znika z kolejki, ale nadpisanie nadal można
          cofnąć tutaj.
        </p>
      </div>

      {isError ? (
        <div
          role="alert"
          className="rounded-lg border border-destructive/40 p-3 text-sm text-destructive"
        >
          <p>Nie udało się pobrać aktywnych nadpisań BTS.</p>
          <button
            type="button"
            className="mt-2 min-h-8 underline underline-offset-4"
            onClick={onRetry}
          >
            Spróbuj ponownie
          </button>
        </div>
      ) : null}

      {isPending ? (
        <p role="status" className="text-sm text-muted-foreground">
          Ładowanie aktywnych nadpisań BTS…
        </p>
      ) : null}

      {!isPending && !isError && overrides.length === 0 ? (
        <p role="status" className="text-sm text-muted-foreground">
          Brak aktywnych nadpisań BTS.
        </p>
      ) : null}

      {overrides.length > 0 ? (
        <ul className="flex flex-col gap-2">
          {overrides.map((override) => (
            <li
              key={override.id}
              data-testid="active-overrides-row"
              className="flex flex-wrap items-center gap-x-3 gap-y-1 rounded-lg border border-border p-3"
            >
              <Badge variant={override.action === 'MATCH' ? 'secondary' : 'outline'}>
                {override.action === 'MATCH' ? 'Połącz' : 'OpenCelliD'}
              </Badge>
              <span className="text-sm font-medium">
                Komórka {override.cell_site_id}
              </span>
              {override.action === 'MATCH' ? (
                <code className="text-xs text-muted-foreground">
                  {override.target_site_key}
                </code>
              ) : null}
              <span className="text-sm text-muted-foreground">
                Uzasadnienie: {override.reason}
              </span>
              <span className="text-xs text-muted-foreground">
                {formatDateTime(override.created_at)}
              </span>
              <Button
                type="button"
                variant="outline"
                size="sm"
                aria-label={`Cofnij nadpisanie BTS ${override.id}`}
                onClick={() => onRevoke(override)}
              >
                Cofnij nadpisanie
              </Button>
            </li>
          ))}
        </ul>
      ) : null}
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
    <li
      data-testid="ambiguous-cell-row"
      className="flex flex-col gap-3 rounded-lg border border-border p-4"
    >
      <div className="flex flex-wrap items-center gap-x-3 gap-y-1">
        <h3 className="font-semibold">
          Komórka {cell.cell_site_id}
          <span className="ml-2 text-sm font-normal text-muted-foreground">
            {cellIdentity(cell)}
          </span>
        </h3>
        <Badge variant="outline">{cell.radio}</Badge>
        {cell.samples !== null && (
          <span className="text-sm text-muted-foreground">
            próbki: {cell.samples}
          </span>
        )}
        {cell.range_m !== null && (
          <span className="text-sm text-muted-foreground">
            zasięg: {cell.range_m} m
          </span>
        )}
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
            Kandydaci UKE w promieniu matchera:
          </p>
          <ul className="flex flex-col gap-2">
            {cell.candidates.map((candidate) => (
              <CandidateCard
                key={candidate.site_key}
                cell={cell}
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
          Brak kompatybilnych kandydatów UKE w promieniu matchera.
        </p>
      ) : null}

      <div className="flex flex-wrap gap-2">
        {!cell.active_override ? (
          <Button
            type="button"
            variant="outline"
            size="sm"
            aria-label={`Zostaw komórkę ${cell.cell_site_id} jako OpenCelliD`}
            onClick={() =>
              onDecision({ cell, action: 'LEAVE_CELL_ONLY', target: null })
            }
          >
            Zostaw jako OpenCelliD
          </Button>
        ) : null}
        <Button asChild variant="ghost" size="sm">
          <Link to={`/map?bts=${encodeURIComponent(`cell:${cell.cell_site_id}`)}`}>
            Zobacz komórkę na mapie
          </Link>
        </Button>
      </div>
    </li>
  )
}

export function BtsReviewQueuePage() {
  const { data, isPending, isError, refetch } = useAmbiguousCells()
  const overview = useBtsOverview()
  const {
    data: overridesData,
    isPending: overridesPending,
    isError: overridesError,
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
    } catch {
      setRevokeError('Nie udało się cofnąć nadpisania.')
    }
  }

  return (
    <section
      data-testid="admin-bts-review-queue-page"
      aria-labelledby="admin-bts-review-queue-title"
      className="flex h-full flex-col gap-4 overflow-y-auto p-6"
    >
      <div className="flex flex-col gap-1">
        <h2 id="admin-bts-review-queue-title" className="text-lg font-semibold">
          Kolejka BTS (niejednoznaczne komórki)
        </h2>
        <p className="max-w-3xl text-sm text-muted-foreground">
          Komórki OpenCelliD, których matcher nie dopasował automatycznie
          (oznaczone jako AMBIGUOUS). Połącz komórkę z wybranym BTS UKE albo
          pozostaw ją jako OpenCelliD. Decyzja zostanie zastosowana przy
          następnym uruchomieniu matchera BTS (co godzinę).
        </p>
        <p
          data-testid="bts-review-queue-uke-attribution"
          className="max-w-3xl text-xs text-muted-foreground"
        >
          {`UKE — ${BTS_UKE_LICENSE} (${BTS_UKE_ATTRIBUTION})`}
        </p>
        <p
          data-testid="bts-review-queue-opencellid-attribution"
          className="max-w-3xl text-xs text-muted-foreground"
        >
          {BTS_OPENCELLID_ATTRIBUTION}
        </p>
      </div>

      {isError ? (
        <div
          role="alert"
          className="rounded-lg border border-destructive/40 p-3 text-sm text-destructive"
        >
          <p>Nie udało się pobrać kolejki BTS.</p>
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
          Ładowanie kolejki BTS…
        </p>
      ) : null}

      {!isPending && !isError && cells.length === 0 ? (
        overview.isPending ? (
          <p role="status" className="text-sm text-muted-foreground">
            Sprawdzanie stanu źródła BTS…
          </p>
        ) : sourceGated ? (
          <div
            role="status"
            data-testid="bts-review-queue-gated"
            className="max-w-3xl rounded-lg border p-3 text-sm"
          >
            <p>
              Źródło BTS_MATCH jest wyłączone albo jego licencja nie jest
              zatwierdzona — kolejka jest ukryta, dopóki źródło nie zostanie
              włączone i zatwierdzone.
            </p>
            <Link
              to="/admin/bts"
              className="mt-2 inline-block underline underline-offset-4"
            >
              Przejdź do przeglądu BTS
            </Link>
          </div>
        ) : opencellidGated ? (
          <div
            role="status"
            data-testid="bts-review-queue-opencellid-gated"
            className="max-w-3xl rounded-lg border p-3 text-sm"
          >
            <p>
              Źródło OPENCELLID jest wyłączone albo jego licencja nie jest
              zatwierdzona — kolejka jest ukryta, dopóki źródło nie zostanie
              włączone i zatwierdzone.
            </p>
            <Link
              to="/admin/bts"
              className="mt-2 inline-block underline underline-offset-4"
            >
              Przejdź do przeglądu BTS
            </Link>
          </div>
        ) : matcherNotRun ? (
          <div
            role="status"
            data-testid="bts-review-queue-not-run"
            className="max-w-3xl rounded-lg border p-3 text-sm"
          >
            <p>
              Matcher BTS jest wyłączony albo nie wykonał jeszcze żadnego
              przebiegu — kolejka pojawi się po pierwszym uruchomieniu
              matchera.
            </p>
            <Link
              to="/admin/bts"
              className="mt-2 inline-block underline underline-offset-4"
            >
              Przejdź do przeglądu BTS
            </Link>
          </div>
        ) : matcherFailed ? (
          <div
            role="alert"
            data-testid="bts-review-queue-matcher-failed"
            className="max-w-3xl rounded-lg border border-destructive/40 p-3 text-sm text-destructive"
          >
            <p>
              Ostatni przebieg matchera BTS zakończył się niepowodzeniem —
              kolejka może być nieaktualna.
            </p>
            <p className="mt-1 break-words">
              Błąd: {overview.data?.worker.last_error ?? 'brak szczegółów'}
            </p>
            <Link
              to="/admin/bts"
              className="mt-2 inline-block underline underline-offset-4"
            >
              Przejdź do przeglądu BTS
            </Link>
          </div>
        ) : overview.isError ? (
          <div
            role="status"
            data-testid="bts-review-queue-overview-error"
            className="max-w-3xl rounded-lg border p-3 text-sm"
          >
            <p>
              Nie można ustalić stanu źródła BTS — spróbuj ponownie, aby
              sprawdzić, czy kolejka jest rzeczywiście pusta.
            </p>
            <button
              type="button"
              className="mt-2 min-h-8 underline underline-offset-4"
              onClick={() => void overview.refetch()}
            >
              Spróbuj ponownie
            </button>
          </div>
        ) : (
          <p role="status" className="text-sm text-muted-foreground">
            Brak niejednoznacznych komórek. Matcher dopasował wszystko albo
            kolejka jest już rozpatrzona.
          </p>
        )
      ) : null}

      {!isError && cells.length > 0 ? (
        <ul className="flex flex-col gap-3">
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
      ) : null}

      <ActiveOverridesSection
        overrides={activeOverrides}
        isPending={overridesPending}
        isError={overridesError}
        onRetry={() => void refetchOverrides()}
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

      <Dialog
        open={revokeTarget !== null}
        onOpenChange={(open) => {
          if (!open) {
            setRevokeTarget(null)
            setRevokeError(null)
          }
        }}
      >
        <DialogContent>
          <DialogHeader>
            <DialogTitle>Cofnij nadpisanie</DialogTitle>
            <DialogDescription>
              {revokeTarget
                ? `Cofnąć nadpisanie komórki ${revokeTarget.cell_site_id}? Następny przebieg matchera wróci do automatycznego dopasowania.`
                : 'Tej operacji nie można cofnąć.'}
            </DialogDescription>
          </DialogHeader>

          {revokeError ? (
            <p
              role="alert"
              className="rounded-lg border border-destructive/40 p-2 text-sm text-destructive"
            >
              {revokeError}
            </p>
          ) : null}

          <DialogFooter>
            <Button
              type="button"
              variant="outline"
              onClick={() => setRevokeTarget(null)}
            >
              Anuluj
            </Button>
            <Button
              type="button"
              variant="destructive"
              disabled={revokeOverride.isPending}
              onClick={() => void confirmRevoke()}
            >
              Cofnij nadpisanie
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>
    </section>
  )
}
