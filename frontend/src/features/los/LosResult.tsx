import type { ReactNode } from 'react'

import { Badge } from '@/components/ui/badge'
import {
  formatBearing,
  formatDb,
  formatDbm,
  formatKm,
  formatMeters,
} from '@/lib/format'
import type { Audibility, LosResponse } from '@/types/api'

const AUDIBILITY_CLASS: Record<Audibility, string> = {
  AUDIBLE: 'border-emerald-500/40 bg-emerald-500/15 text-emerald-400',
  MARGINAL: 'border-amber-500/40 bg-amber-500/15 text-amber-400',
  OUT_OF_RANGE: 'border-slate-500/40 bg-slate-500/15 text-slate-400',
}

function Fact({ label, children }: { label: string; children: ReactNode }) {
  return (
    <div className="flex flex-col gap-0.5">
      <dt className="text-[0.7rem] tracking-wide text-muted-foreground uppercase">
        {label}
      </dt>
      <dd className="text-sm">{children}</dd>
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
      className="flex flex-col gap-3 rounded-lg border border-border p-3"
    >
      <div className="flex flex-wrap items-center gap-1.5">
        <Badge
          variant="outline"
          className={
            result.los_clear
              ? 'border-emerald-500/40 bg-emerald-500/15 text-emerald-400'
              : 'border-red-500/40 bg-red-500/15 text-red-400'
          }
        >
          {result.los_clear ? 'LOS: czysty' : 'LOS: zablokowany'}
        </Badge>
        <Badge
          variant="outline"
          className={AUDIBILITY_CLASS[result.audibility]}
        >
          {result.audibility}
        </Badge>
      </div>

      <dl className="grid grid-cols-2 gap-x-3 gap-y-2">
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
