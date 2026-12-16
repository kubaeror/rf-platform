import type { ReactNode } from 'react'

import { StatusBadge, type StatusTone } from '@/components/data/status-badge'
import {
  formatBearing,
  formatDb,
  formatDbm,
  formatKm,
  formatMeters,
} from '@/lib/format'
import { isKnownLabel, labelOf } from '@/lib/labels'
import type { Audibility, LosResponse } from '@/types/api'

const AUDIBILITY_TONE: Record<Audibility, StatusTone> = {
  AUDIBLE: 'success',
  MARGINAL: 'warning',
  OUT_OF_RANGE: 'danger',
}

function audibilityTone(audibility: string): StatusTone {
  if (
    audibility === 'AUDIBLE' ||
    audibility === 'MARGINAL' ||
    audibility === 'OUT_OF_RANGE'
  ) {
    return AUDIBILITY_TONE[audibility]
  }

  return 'neutral'
}

function Fact({ label, children }: { label: string; children: ReactNode }) {
  return (
    <div className="flex min-w-0 flex-col gap-0.5">
      <dt className="text-[0.7rem] tracking-wide text-muted-foreground uppercase">
        {label}
      </dt>
      <dd className="min-w-0 text-sm break-words">{children}</dd>
    </div>
  )
}

export interface LosResultProps {
  result: LosResponse
}

/** The LOS result card: verdict badges plus every computed value. */
export function LosResult({ result }: LosResultProps) {
  return (
    <section
      aria-label="Wynik LOS"
      className="flex min-w-0 flex-col gap-3 rounded-lg border border-border p-3"
    >
      <div className="flex flex-wrap items-center gap-1.5">
        <StatusBadge tone={result.los_clear ? 'success' : 'danger'}>
          {result.los_clear ? 'LOS: czysty' : 'LOS: zablokowany'}
        </StatusBadge>
        <StatusBadge tone={audibilityTone(result.audibility)}>
          {labelOf('audibility', result.audibility)}
          {!isKnownLabel('audibility', result.audibility) ? (
            <code className="font-mono text-[10px] opacity-70">
              {result.audibility}
            </code>
          ) : null}
        </StatusBadge>
      </div>

      <dl className="grid min-w-0 grid-cols-1 gap-x-3 gap-y-2 sm:grid-cols-2">
        <Fact label="Dystans">{formatKm(result.distance_km)}</Fact>
        <Fact label="Azymut">{formatBearing(result.bearing_deg)}</Fact>
        <Fact label="EIRP">{formatDbm(result.eirp_dbm)}</Fact>
        <Fact label="Straty">{formatDb(result.path_loss_db)}</Fact>
        <Fact label="Odbiór">{formatDbm(result.received_power_dbm)}</Fact>
        <Fact label="Krzywizna">
          {formatMeters(result.curvature_drop_m)}
        </Fact>
        <Fact label="Promień Fresnela">
          {formatMeters(result.fresnel_radius_m)}
        </Fact>
      </dl>
    </section>
  )
}
