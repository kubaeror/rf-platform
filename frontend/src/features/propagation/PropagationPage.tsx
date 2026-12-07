import { useNavigate } from 'react-router-dom'

import { Badge } from '@/components/ui/badge'
import { Skeleton } from '@/components/ui/skeleton'
import { useUiStore } from '@/stores/ui'

import {
  AlertsCard,
  DrapCard,
  GeomagneticCard,
  HfConditionsHero,
  ProtonCard,
  SolarCycleCard,
  SolarWindCard,
  XrayCard,
} from './PropagationCards'
import { SPACE_WEATHER_ATTRIBUTION } from './format'
import {
  usePropagationSeries,
  usePropagationSummary,
} from './usePropagation'

function LoadingCards() {
  return (
    <div
      data-testid="propagation-loading"
      role="status"
      aria-label="Ładowanie danych propagacji"
      className="grid gap-4 lg:grid-cols-2"
    >
      <Skeleton className="h-40 w-full" />
      <Skeleton className="h-40 w-full" />
      <Skeleton className="h-40 w-full" />
      <Skeleton className="h-40 w-full" />
    </div>
  )
}

/**
 * Read-only NOAA SWPC space-weather dashboard. It never writes station data;
 * the D-RAP overlay is a map-only visualisation of HAF MHz.
 */
export function PropagationPage() {
  const navigate = useNavigate()
  const setAsOf = useUiStore((state) => state.setAsOf)
  const setFilters = useUiStore((state) => state.setFilters)
  const summaryQuery = usePropagationSummary()
  const summary = summaryQuery.data

  const kpSeries = usePropagationSeries('kp_3h', 72)
  const speedSeries = usePropagationSeries('solar_wind_speed', 24)
  const densitySeries = usePropagationSeries('solar_wind_density', 24)
  const btSeries = usePropagationSeries('imf_bt', 24)
  const bzSeries = usePropagationSeries('imf_bz_gsm', 24)
  const xraySeries = usePropagationSeries('xray_flux', 24)
  const protonSeries = usePropagationSeries('proton_flux', 24)
  const f107Series = usePropagationSeries('f107', 720)
  const ssnSeries = usePropagationSeries('solar_cycle_ssn_smoothed', 8760)

  function showDrapOnMap() {
    // The D-RAP grid is current-state only, so leave historical mode before
    // enabling the overlay; otherwise the toggle would stay hidden on the map.
    setAsOf(null)
    setFilters({ showDrapHaf: true })
    navigate('/map')
  }

  return (
    <section
      data-testid="propagation-page"
      aria-labelledby="propagation-title"
      className="flex h-full flex-col gap-4 overflow-y-auto p-6"
    >
      <header className="flex flex-wrap items-start justify-between gap-3">
        <div className="flex flex-col gap-1">
          <h2 id="propagation-title" className="text-lg font-semibold">
            Propagacja
          </h2>
          <p className="max-w-3xl text-sm text-muted-foreground">
            Warunki jonosferyczne i aktywność słoneczna z NOAA SWPC. Dane
            orientacyjne; warunki HF mogą się zmieniać lokalnie.
          </p>
        </div>
        <Badge variant="outline">NOAA SWPC</Badge>
      </header>

      {summaryQuery.isError ? (
        <div
          role="alert"
          className="rounded-lg border border-destructive/40 p-3 text-sm text-destructive"
        >
          <p>
            {summary
              ? 'Nie udało się odświeżyć podsumowania. Pokazuję ostatnie znane dane.'
              : 'Nie udało się pobrać danych propagacji.'}
          </p>
          <button
            type="button"
            className="mt-2 min-h-8 underline underline-offset-4"
            onClick={() => void summaryQuery.refetch()}
          >
            Spróbuj ponownie
          </button>
        </div>
      ) : null}

      {summaryQuery.isPending && !summary ? <LoadingCards /> : null}

      {summary ? (
        <>
          <HfConditionsHero summary={summary} />

          <div className="grid gap-4 lg:grid-cols-2">
            <GeomagneticCard
              card={summary.geomagnetic}
              scales={summary.scales}
              series={kpSeries.data}
            />
            <SolarWindCard
              card={summary.solar_wind}
              speedSeries={speedSeries.data}
              densitySeries={densitySeries.data}
              btSeries={btSeries.data}
              bzSeries={bzSeries.data}
            />
            <XrayCard
              card={summary.xray}
              scales={summary.scales}
              series={xraySeries.data}
            />
            <ProtonCard
              card={summary.proton}
              scales={summary.scales}
              series={protonSeries.data}
            />
            <DrapCard
              card={summary.drap}
              onShowOnMap={showDrapOnMap}
            />
            <SolarCycleCard
              card={summary.f107}
              f107Series={f107Series.data}
              ssnSeries={ssnSeries.data}
            />
          </div>

          <AlertsCard card={summary.alerts} />
        </>
      ) : null}

      <p
        data-testid="propagation-attribution"
        className="mt-auto text-xs text-muted-foreground"
      >
        {SPACE_WEATHER_ATTRIBUTION}
      </p>
    </section>
  )
}
