import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { cn } from '@/lib/utils'
import { useChartPalette } from '@/theme/chartPalette'
import type {
  PropagationAlertsCard,
  PropagationDrapCard,
  PropagationF107Card,
  PropagationGeomagneticCard,
  PropagationProtonCard,
  PropagationScalesCard,
  PropagationSeriesResponse,
  PropagationSolarWindCard,
  PropagationSummary,
  PropagationXrayCard,
} from '@/types/api'

import {
  CardAsOf,
  EmptyData,
  Metric,
  MiniTrend,
  PropagationCard,
} from './PropagationCard'
import { Sparkline, type SeriesChartState } from './Sparkline'
import {
  DRAP_HAF_LEGEND_LABEL,
  DRAP_LEGEND,
} from './drapLayer'
import {
  formatDecimal,
  formatDensity,
  formatFlux,
  formatHafMhz,
  formatKp,
  formatNt,
  formatPfu,
  formatSfu,
  formatSpeed,
  formatUtcDateTime,
  hfConditionSummary,
  kpColour,
  latestSeriesValue,
  latestTimestamp,
  scaleBadge,
  scaleTextLabel,
  seriesValues,
  xrayClassFromFlux,
} from './format'

function hasValue(value: number | null | undefined): boolean {
  return value !== null && value !== undefined && Number.isFinite(value)
}

function HeroTile({
  label,
  value,
  detail,
  note,
  accent,
}: {
  label: string
  value: string
  detail: string
  note: string
  accent?: string
}) {
  return (
    <div className="flex min-w-0 flex-col gap-1 rounded-lg border border-border/70 bg-background/40 p-3">
      <span className="text-[11px] font-semibold tracking-wide text-muted-foreground uppercase">
        {label}
      </span>
      <span className={cn('text-2xl font-semibold break-words', accent)}>
        {value}
      </span>
      <span className="text-xs text-muted-foreground">{detail}</span>
      <span className="text-[11px] text-muted-foreground/80">{note}</span>
    </div>
  )
}

/** HF conditions now: the four headline products in one strip. */
export function HfConditionsHero({
  summary,
}: {
  summary: PropagationSummary
}) {
  const { geomagnetic, scales, xray, proton, drap } = summary
  const asOf = latestTimestamp([
    geomagnetic.as_of,
    scales.as_of,
    xray.as_of,
    proton.as_of,
    drap.as_of,
  ])
  const stale = [geomagnetic, scales, xray, proton, drap].some(
    (card) => card.stale,
  )
  const kpValue = geomagnetic.kp_3h ?? geomagnetic.kp_estimated
  const xrayClass =
    xray.class ?? xrayClassFromFlux(xray.flux_wm2) ?? null
  const condition = hfConditionSummary({
    gScale: scales.g_scale,
    rScale: scales.r_scale,
    sScale: scales.s_scale,
    hafMax: drap.poland_haf_max_mhz,
  })
  const accent =
    (scales.s_scale ?? 0) >= 1 || (scales.r_scale ?? 0) >= 1
      ? 'text-destructive'
      : (scales.g_scale ?? 0) >= 1
        ? 'text-warning'
        : 'text-foreground'

  return (
    <section
      data-testid="hf-conditions-hero"
      aria-labelledby="hf-conditions-hero-title"
      className="@container flex min-w-0 flex-col gap-4 rounded-xl border border-border bg-card p-5 shadow-sm"
    >
      <header className="flex flex-wrap items-start justify-between gap-3">
        <div className="flex flex-col gap-1">
          <h3 id="hf-conditions-hero-title" className="text-sm font-semibold">
            Warunki HF teraz
          </h3>
          <p className="text-sm text-muted-foreground">{condition}</p>
        </div>
        <CardAsOf asOf={asOf} stale={stale} />
      </header>

      <div className="grid min-w-0 gap-3 @lg:grid-cols-2 @4xl:grid-cols-4">
        <HeroTile
          label="Kp / G"
          value={`Kp ${formatKp(kpValue)}`}
          detail={`${scaleBadge('G', scales.g_scale)} · ${scaleTextLabel(scales.g_text)}`}
          note={
            hasValue(geomagnetic.kp_3h)
              ? 'Kp 3h oficjalny'
              : hasValue(geomagnetic.kp_estimated)
                ? 'Kp 1m szacowany'
                : 'brak danych'
          }
          accent={accent}
        />
        <HeroTile
          label="Rentgen / R"
          value={xrayClass ?? '—'}
          detail={`${scaleBadge('R', scales.r_scale)} · ${scaleTextLabel(scales.r_text)}`}
          note="Klasa rentgenowska"
        />
        <HeroTile
          label="Protony ≥10 MeV / S"
          value={hasValue(proton.ge10mev_pfu) ? `${formatPfu(proton.ge10mev_pfu)} pfu` : '—'}
          detail={`${scaleBadge('S', scales.s_scale)} · ${scaleTextLabel(scales.s_text)}`}
          note="Strumień protonów"
        />
        <HeroTile
          label="D-RAP Polska"
          value={formatHafMhz(drap.poland_haf_max_mhz)}
          detail="maks. HAF nad Polską"
          note="HAF dla absorpcji 1 dB"
        />
      </div>
    </section>
  )
}

function KpGauge({
  value,
  palette,
}: {
  value: number | null
  palette: ReturnType<typeof useChartPalette>
}) {
  const bounded = Math.min(Math.max(value ?? 0, 0), 9)
  const fraction = bounded / 9
  const label = value === null ? 'Kp —' : `Kp ${formatKp(value)}`

  return (
    <div
      data-testid="kp-gauge"
      role="img"
      aria-label={`${label} w skali 0–9`}
      className="flex w-full max-w-36 shrink-0 flex-col items-center gap-1 self-center @md:w-36 @md:self-auto"
    >
      <svg viewBox="0 0 120 72" className="w-full max-w-36">
        <path
          d="M10 62 A50 50 0 0 1 110 62"
          pathLength={100}
          fill="none"
          stroke={palette.gaugeTrack}
          strokeWidth={10}
          strokeLinecap="round"
        />
        <path
          d="M10 62 A50 50 0 0 1 110 62"
          pathLength={100}
          fill="none"
          stroke={kpColour(value, palette)}
          strokeWidth={10}
          strokeLinecap="round"
          strokeDasharray={`${fraction * 100} 100`}
        />
      </svg>
      <span className="text-2xl font-semibold">{label}</span>
      <span className="text-[11px] text-muted-foreground">
        skala 0–9 (G)
      </span>
    </div>
  )
}

export function GeomagneticCard({
  card,
  scales,
  series,
  seriesState,
}: {
  card: PropagationGeomagneticCard
  scales: PropagationScalesCard
  series: PropagationSeriesResponse | undefined
  seriesState?: SeriesChartState
}) {
  const palette = useChartPalette()
  const values = seriesValues(series)
  const gaugeValue = card.kp_3h ?? card.kp_estimated
  const hasData = hasValue(card.kp_3h) || hasValue(card.kp_estimated)
  const asOf = latestTimestamp([card.as_of, scales.as_of])
  const stale = card.stale || scales.stale

  return (
    <PropagationCard
      id="geomagnetic-card"
      title="Pole geomagnetyczne"
      description="Kp i skala G — wartości oficjalne i szacowane są zawsze rozdzielone."
      asOf={asOf}
      stale={stale}
    >
      {hasData ? (
        <div className="flex min-w-0 flex-col gap-4 @md:flex-row @md:items-start">
          <KpGauge value={gaugeValue} palette={palette} />
          <dl className="grid min-w-0 flex-1 gap-1 @sm:grid-cols-2">
            <Metric
              label="Kp 3h (oficjalny)"
              value={formatKp(card.kp_3h)}
              sub={formatUtcDateTime(card.kp_3h_valid_at)}
            />
            <Metric
              label="Kp 1m (szacowany)"
              value={formatKp(card.kp_estimated)}
              sub={formatUtcDateTime(card.kp_estimated_at)}
            />
            <Metric
              label="Skala G"
              value={scaleBadge('G', scales.g_scale)}
              sub={scaleTextLabel(scales.g_text)}
            />
          </dl>
        </div>
      ) : (
        <EmptyData />
      )}

      <MiniTrend
        label="Kp 3h"
        values={values}
        unit="Kp"
        windowLabel="72 h"
        colour={kpColour(gaugeValue, palette)}
        testId="kp-sparkline"
        state={seriesState}
      />
    </PropagationCard>
  )
}

export function SolarWindCard({
  card,
  speedSeries,
  densitySeries,
  btSeries,
  bzSeries,
  speedState,
  densityState,
  btState,
  bzState,
}: {
  card: PropagationSolarWindCard
  speedSeries: PropagationSeriesResponse | undefined
  densitySeries: PropagationSeriesResponse | undefined
  btSeries: PropagationSeriesResponse | undefined
  bzSeries: PropagationSeriesResponse | undefined
  speedState?: SeriesChartState
  densityState?: SeriesChartState
  btState?: SeriesChartState
  bzState?: SeriesChartState
}) {
  const palette = useChartPalette()
  const hasData =
    hasValue(card.speed_kms) ||
    hasValue(card.density_pcm3) ||
    hasValue(card.bt_nt) ||
    hasValue(card.bz_nt)
  const southward = hasValue(card.bz_nt) && (card.bz_nt ?? 0) < 0
  const bzValues = seriesValues(bzSeries)

  return (
    <PropagationCard
      id="solar-wind-card"
      title="Wiatr słoneczny"
      description="Prędkość, gęstość i pole międzyplanetarne; południowy Bz jest geoeffektywny."
      asOf={card.as_of}
      stale={card.stale}
    >
      {hasData ? (
        <dl className="grid min-w-0 gap-1 @sm:grid-cols-2">
          <Metric label="Prędkość" value={formatSpeed(card.speed_kms)} />
          <Metric label="Gęstość" value={formatDensity(card.density_pcm3)} />
          <Metric label="Bt" value={formatNt(card.bt_nt)} />
          <Metric
            label="Bz (GSM)"
            value={formatNt(card.bz_nt)}
            sub={
              southward
                ? 'Bz południowy — sprzężenie z magnetosferą'
                : hasValue(card.bz_nt)
                  ? 'Bz północny'
                  : undefined
            }
            highlight={southward}
          />
        </dl>
      ) : (
        <EmptyData />
      )}

      <div className="grid min-w-0 gap-3 @sm:grid-cols-2">
        <MiniTrend
          label="Prędkość"
          values={seriesValues(speedSeries)}
          unit="km/s"
          windowLabel="24 h"
          colour={palette.series.speed}
          digits={0}
          state={speedState}
        />
        <MiniTrend
          label="Gęstość"
          values={seriesValues(densitySeries)}
          unit="cm⁻³"
          windowLabel="24 h"
          colour={palette.series.density}
          state={densityState}
        />
        <MiniTrend
          label="Bt"
          values={seriesValues(btSeries)}
          unit="nT"
          windowLabel="24 h"
          colour={palette.series.bt}
          state={btState}
        />
        <MiniTrend
          label="Bz"
          values={bzValues}
          unit="nT"
          windowLabel="24 h"
          colour={
            bzValues.length > 0 && bzValues[bzValues.length - 1] < 0
              ? palette.series.bzSouth
              : palette.series.bzNorth
          }
          zeroLine
          state={bzState}
        />
      </div>
    </PropagationCard>
  )
}

export function XrayCard({
  card,
  scales,
  series,
  seriesState,
}: {
  card: PropagationXrayCard
  scales: PropagationScalesCard
  series: PropagationSeriesResponse | undefined
  seriesState?: SeriesChartState
}) {
  const palette = useChartPalette()
  const xrayClass = card.class ?? xrayClassFromFlux(card.flux_wm2)
  const hasData = xrayClass !== null || hasValue(card.flux_wm2)
  const logValues = seriesValues(series)
    .filter((value) => value > 0)
    .map((value) => Math.log10(value))
  const asOf = latestTimestamp([card.as_of, scales.as_of])
  const stale = card.stale || scales.stale

  return (
    <PropagationCard
      id="xray-card"
      title="Rentgen / blackout radiowy"
      description="Klasa A/B/C/M/X i skala R; degradacja HF występuje po stronie dziennej."
      asOf={asOf}
      stale={stale}
    >
      {hasData ? (
        <div className="flex flex-wrap items-end justify-between gap-4">
          <div className="flex flex-col gap-0.5">
            <span className="text-3xl font-semibold">{xrayClass ?? '—'}</span>
            <span className="text-xs text-muted-foreground">
              {formatFlux(card.flux_wm2)}
            </span>
          </div>
          <div className="flex flex-col items-end gap-0.5">
            <Badge variant="outline" className="text-sm">
              {scaleBadge('R', scales.r_scale)}
            </Badge>
            <span className="text-xs text-muted-foreground">
              {scaleTextLabel(scales.r_text)}
            </span>
          </div>
        </div>
      ) : (
        <EmptyData />
      )}

      <div className="flex flex-col gap-0.5">
        <div className="flex items-baseline justify-between gap-2 text-xs">
          <span className="text-muted-foreground">Strumień rentgenowski</span>
          <span className="text-muted-foreground">24 h · skala log</span>
        </div>
        <Sparkline
          values={logValues}
          label="Strumień rentgenowski, ostatnie 24 godziny, skala logarytmiczna"
          colour={palette.series.xray}
          testId="xray-sparkline"
          {...(seriesState ?? {})}
        />
      </div>
    </PropagationCard>
  )
}

export function ProtonCard({
  card,
  scales,
  series,
  seriesState,
}: {
  card: PropagationProtonCard
  scales: PropagationScalesCard
  series: PropagationSeriesResponse | undefined
  seriesState?: SeriesChartState
}) {
  const palette = useChartPalette()
  const asOf = latestTimestamp([card.as_of, scales.as_of])
  const stale = card.stale || scales.stale

  return (
    <PropagationCard
      id="proton-card"
      title="Burza radiacyjna"
      description="Protony ≥10 MeV i skala S; zagrożenie dla satelitów i HF na dużych szerokościach."
      asOf={asOf}
      stale={stale}
    >
      {hasValue(card.ge10mev_pfu) ? (
        <div className="flex flex-wrap items-end justify-between gap-4">
          <div className="flex flex-col gap-0.5">
            <span className="text-3xl font-semibold">
              {formatPfu(card.ge10mev_pfu)} pfu
            </span>
            <span className="text-xs text-muted-foreground">≥10 MeV</span>
          </div>
          <div className="flex flex-col items-end gap-0.5">
            <Badge variant="outline" className="text-sm">
              {scaleBadge('S', scales.s_scale)}
            </Badge>
            <span className="text-xs text-muted-foreground">
              {scaleTextLabel(scales.s_text)}
            </span>
          </div>
        </div>
      ) : (
        <EmptyData />
      )}

      <MiniTrend
        label="Protony ≥10 MeV"
        values={seriesValues(series)}
        unit="pfu"
        windowLabel="24 h"
        colour={palette.series.proton}
        digits={2}
        testId="proton-sparkline"
        state={seriesState}
      />
    </PropagationCard>
  )
}

export function DrapCard({
  card,
  onShowOnMap,
}: {
  card: PropagationDrapCard
  onShowOnMap: () => void
}) {
  const hasData =
    hasValue(card.poland_haf_max_mhz) ||
    hasValue(card.poland_haf_mean_mhz)

  return (
    <PropagationCard
      id="drap-card"
      title="Absorpcja D-RAP nad Polską"
      description="Najwyższa częstotliwość objęta absorpcją 1 dB (HAF), a nie wartość absorpcji w dB."
      asOf={card.as_of}
      stale={card.stale}
      action={
        <Button
          type="button"
          variant="outline"
          size="sm"
          aria-label="Pokaż warstwę D-RAP na mapie"
          onClick={onShowOnMap}
        >
          Pokaż na mapie
        </Button>
      }
    >
      {hasData ? (
        <dl className="grid min-w-0 gap-1 @sm:grid-cols-2">
          <Metric
            label="Maksimum HAF"
            value={formatHafMhz(card.poland_haf_max_mhz)}
          />
          <Metric
            label="Średnia HAF"
            value={formatHafMhz(card.poland_haf_mean_mhz)}
          />
        </dl>
      ) : (
        <EmptyData />
      )}

      <div className="flex flex-col gap-2">
        <h4 className="text-xs font-semibold tracking-wide text-muted-foreground uppercase">
          {DRAP_HAF_LEGEND_LABEL}
        </h4>
        <ul className="grid grid-cols-1 gap-x-3 gap-y-1 @sm:grid-cols-2 @2xl:grid-cols-3">
          {DRAP_LEGEND.map((entry) => (
            <li key={entry.label} className="flex items-center gap-1.5 text-xs">
              <span
                aria-hidden="true"
                className="size-3 shrink-0 rounded-sm border border-border"
                style={{ backgroundColor: entry.colour }}
              />
              <span className="font-mono">{entry.label}</span>
              <span className="text-muted-foreground">{entry.note}</span>
            </li>
          ))}
        </ul>
        <p className="text-xs text-muted-foreground">
          0–3 MHz oznacza brak lub niskie znaczenie dla HF; 5–10 MHz to
          umiarkowana absorpcja, a powyżej 10 MHz — znacząca.
        </p>
      </div>
    </PropagationCard>
  )
}

export function SolarCycleCard({
  card,
  f107Series,
  ssnSeries,
  f107State,
  ssnState,
}: {
  card: PropagationF107Card
  f107Series: PropagationSeriesResponse | undefined
  ssnSeries: PropagationSeriesResponse | undefined
  f107State?: SeriesChartState
  ssnState?: SeriesChartState
}) {
  const palette = useChartPalette()
  const f107Values = seriesValues(f107Series)
  const ssnValues = seriesValues(ssnSeries)
  const ssn = latestSeriesValue(ssnSeries)
  const hasData =
    hasValue(card.sfu) || f107Values.length > 0 || ssnValues.length > 0
  const asOf = latestTimestamp([
    card.as_of,
    f107Series?.as_of,
    ssnSeries?.as_of,
  ])
  const stale =
    card.stale || Boolean(f107Series?.stale) || Boolean(ssnSeries?.stale)

  return (
    <PropagationCard
      id="solar-cycle-card"
      title="F10.7 i cykl słoneczny"
      description="Kontekst cyklu: strumień radiowy Słońca i wygładzona liczba plam."
      asOf={asOf}
      stale={stale}
    >
      {hasData ? (
        <dl className="grid min-w-0 gap-1 @sm:grid-cols-2">
          <Metric label="F10.7" value={formatSfu(card.sfu)} />
          <Metric
            label="SSN (wygładzony)"
            value={ssn === null ? '—' : formatDecimal(ssn, 0)}
          />
        </dl>
      ) : (
        <EmptyData />
      )}

      <div className="grid min-w-0 gap-3 @sm:grid-cols-2">
        <MiniTrend
          label="F10.7"
          values={f107Values}
          unit="sfu"
          windowLabel="30 dni"
          colour={palette.series.f107}
          digits={0}
          state={f107State}
        />
        <MiniTrend
          label="SSN"
          values={ssnValues}
          unit="SSN"
          windowLabel="12 miesięcy"
          colour={palette.series.ssn}
          digits={0}
          state={ssnState}
        />
      </div>
    </PropagationCard>
  )
}

export function AlertsCard({ card }: { card: PropagationAlertsCard }) {
  return (
    <PropagationCard
      id="alerts-card"
      title="Najnowsze alerty SWPC"
      description="Ostrzeżenia, zegarki i komunikaty NOAA SWPC (najnowsze pierwsze)."
      asOf={card.as_of}
      stale={card.stale}
    >
      {card.alerts.length === 0 ? (
        <EmptyData message="Brak alertów." />
      ) : (
        <ul className="flex flex-col gap-2">
          {card.alerts.map((alert) => (
            <li
              key={alert.id}
              className="flex flex-col gap-1 rounded-md border border-border/70 p-3"
            >
              <div className="flex flex-wrap items-center gap-2 text-xs text-muted-foreground">
                <Badge variant="outline">{alert.product_id}</Badge>
                {alert.message_code ? (
                  <span>{alert.message_code}</span>
                ) : null}
                <span>{formatUtcDateTime(alert.issue_datetime)}</span>
              </div>
              <p className="text-sm whitespace-pre-wrap">{alert.message}</p>
            </li>
          ))}
        </ul>
      )}
    </PropagationCard>
  )
}
