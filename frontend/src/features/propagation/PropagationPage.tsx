import { useNavigate } from 'react-router-dom'

import { ErrorState } from '@/components/data/error-state'
import { QueryState } from '@/components/data/query-state'
import { PageHeader } from '@/components/layout/page-header'
import { Badge } from '@/components/ui/badge'
import { Skeleton } from '@/components/ui/skeleton'
import { mapHref } from '@/features/map/mapLinks'
import { layersFromFilters } from '@/features/map/mapSearch'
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
import type { SeriesChartState } from './Sparkline'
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
      className="grid min-w-0 gap-4 @5xl:grid-cols-2"
    >
      <Skeleton className="h-40 w-full" />
      <Skeleton className="h-40 w-full" />
      <Skeleton className="h-40 w-full" />
      <Skeleton className="h-40 w-full" />
    </div>
  )
}

function seriesChartState(query: {
  isPending: boolean
  isError: boolean
  error: unknown
  refetch: () => Promise<unknown>
}): SeriesChartState {
  return {
    isPending: query.isPending,
    isError: query.isError,
    error: query.error,
    onRetry: () => {
      void query.refetch()
    },
  }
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

  const kpState = seriesChartState(kpSeries)
  const speedState = seriesChartState(speedSeries)
  const densityState = seriesChartState(densitySeries)
  const btState = seriesChartState(btSeries)
  const bzState = seriesChartState(bzSeries)
  const xrayState = seriesChartState(xraySeries)
  const protonState = seriesChartState(protonSeries)
  const f107State = seriesChartState(f107Series)
  const ssnState = seriesChartState(ssnSeries)

  function showDrapOnMap() {
    // The D-RAP grid is current-state only, so leave historical mode before
    // enabling the overlay; otherwise the toggle would stay hidden on the map.
    // Layers are URL-owned: include the complete active layer set so MapPage
    // applies the overlay instead of resetting layers to the URL defaults.
    const layers = layersFromFilters({
      ...useUiStore.getState().filters,
      showDrapHaf: true,
    })
    setAsOf(null)
    setFilters({ showDrapHaf: true })
    navigate(mapHref({ asOf: null, layers }))
  }

  return (
    <section
      data-testid="propagation-page"
      aria-label="Propagacja"
      className="@container flex min-w-0 flex-col gap-4"
    >
      <PageHeader
        title="Propagacja"
        description="Warunki jonosferyczne i aktywność słoneczna z NOAA SWPC. Dane orientacyjne; warunki HF mogą się zmieniać lokalnie."
        actions={<Badge variant="outline">NOAA SWPC</Badge>}
      />

      <QueryState
        isPending={summaryQuery.isPending && !summary}
        isError={summaryQuery.isError && !summary}
        error={summaryQuery.error}
        onRetry={() => void summaryQuery.refetch()}
        errorFallback="Nie udało się pobrać danych propagacji."
        loading={<LoadingCards />}
      >
        {summary ? (
          <>
            {summaryQuery.isError ? (
              <ErrorState
                message="Nie udało się odświeżyć podsumowania. Pokazuję ostatnie znane dane."
                onRetry={() => void summaryQuery.refetch()}
              />
            ) : null}

            <HfConditionsHero summary={summary} />

            <div className="grid min-w-0 gap-4 @5xl:grid-cols-2">
              <GeomagneticCard
                card={summary.geomagnetic}
                scales={summary.scales}
                series={kpSeries.data}
                seriesState={kpState}
              />
              <SolarWindCard
                card={summary.solar_wind}
                speedSeries={speedSeries.data}
                densitySeries={densitySeries.data}
                btSeries={btSeries.data}
                bzSeries={bzSeries.data}
                speedState={speedState}
                densityState={densityState}
                btState={btState}
                bzState={bzState}
              />
              <XrayCard
                card={summary.xray}
                scales={summary.scales}
                series={xraySeries.data}
                seriesState={xrayState}
              />
              <ProtonCard
                card={summary.proton}
                scales={summary.scales}
                series={protonSeries.data}
                seriesState={protonState}
              />
              <DrapCard
                card={summary.drap}
                onShowOnMap={showDrapOnMap}
              />
              <SolarCycleCard
                card={summary.f107}
                f107Series={f107Series.data}
                ssnSeries={ssnSeries.data}
                f107State={f107State}
                ssnState={ssnState}
              />
            </div>

            <AlertsCard card={summary.alerts} />
          </>
        ) : null}
      </QueryState>

      <p
        data-testid="propagation-attribution"
        className="mt-auto text-xs text-muted-foreground"
      >
        {SPACE_WEATHER_ATTRIBUTION}
      </p>
    </section>
  )
}
