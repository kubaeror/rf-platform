import { PageHeader } from '@/components/layout/page-header'
import {
  Tabs,
  TabsContent,
  TabsList,
  TabsTrigger,
} from '@/components/ui/tabs'
import { useSectionSearch } from '@/features/open-data/useOpenDataSearch'

import { AsnDetailPanel } from './AsnDetailPanel'
import { BandwidthSection } from './BandwidthSection'
import { CityCompare } from './CityCompare'
import { CityDetailPanel } from './CityDetailPanel'
import { CityList } from './CityList'
import { ConnectivitySection } from './ConnectivitySection'
import { CoverageSection } from './CoverageSection'
import { FacilityDetailPanel } from './FacilityDetailPanel'
import { FacilityList } from './FacilityList'
import { GraphPanel } from './GraphPanel'
import { HistorySection } from './HistorySection'
import { IxpsList } from './IxpsList'
import { LandingsList } from './LandingsList'
import { NetworkAnalyticsSection } from './NetworkAnalyticsSection'
import { NetworkSourcesPanel } from './NetworkSourcesPanel'
import { OutagesSection } from './OutagesSection'
import { RouteDetailPanel } from './RouteDetailPanel'
import { RoutesList } from './RoutesList'
import { RoutingSection } from './RoutingSection'
import { NETWORK_TABS, networkSearchCodec, type NetworkTab } from './networkSearch'

const TAB_LABELS: Record<NetworkTab, string> = {
  cities: 'Miasta',
  facilities: 'Obiekty',
  ixps: 'IXP',
  routes: 'Trasy',
  landings: 'Punkty lądowania',
  connectivity: 'Łączność',
  bandwidth: 'Przepustowość',
  analytics: 'Analityka',
  routing: 'ASN i routing',
  outages: 'Awarie i ruch',
  coverage: 'Pokrycie',
  sources: 'Źródła',
  history: 'Historia i trendy',
  graph: 'Ścieżki i odporność',
}

export function NetworkPage() {
  const { value, writeSearch } = useSectionSearch(networkSearchCodec)

  function addToCompare(cityId: number) {
    if (value.compare.includes(cityId) || value.compare.length >= 3) {
      return
    }
    writeSearch({ ...value, compare: [...value.compare, cityId] })
  }

  return (
    <section
      data-testid="network-page"
      aria-label="Sieć i miasta"
      className="flex min-w-0 flex-col gap-4"
    >
      <PageHeader
        title="Sieć i miasta"
        description="Miasta, obiekty infrastruktury, punkty wymiany ruchu (IXP), trasy światłowodowe i kable podmorskie, punkty lądowania, łączność, przepustowość i źródła danych sieciowych."
      />

      <Tabs
        value={value.tab}
        onValueChange={(next) => {
          const tab = next as NetworkTab
          writeSearch({
            ...value,
            tab,
            type: tab === 'facilities' ? value.type : null,
            facility: tab === 'facilities' ? value.facility : null,
            route: tab === 'routes' ? value.route : null,
            routingAsn: tab === 'routing' ? value.routingAsn : null,
            page: 1,
          })
        }}
        className="min-w-0"
      >
        <TabsList
          aria-label="Sekcje Sieci i miast"
          className="flex w-full min-w-0 max-w-full justify-start sm:w-fit sm:justify-center"
        >
          {NETWORK_TABS.map((tab) => (
            <TabsTrigger key={tab} value={tab} className="flex-none">
              {TAB_LABELS[tab]}
            </TabsTrigger>
          ))}
        </TabsList>

        <TabsContent value="cities" className="min-w-0">
          <CityList />
        </TabsContent>
        <TabsContent value="facilities" className="min-w-0">
          <FacilityList />
        </TabsContent>
        <TabsContent value="ixps" className="min-w-0">
          <IxpsList />
        </TabsContent>
        <TabsContent value="routes" className="min-w-0">
          <RoutesList />
        </TabsContent>
        <TabsContent value="landings" className="min-w-0">
          <LandingsList />
        </TabsContent>
        <TabsContent value="connectivity" className="min-w-0">
          <ConnectivitySection />
        </TabsContent>
        <TabsContent value="bandwidth" className="min-w-0">
          <BandwidthSection />
        </TabsContent>
        <TabsContent value="analytics" className="min-w-0">
          <NetworkAnalyticsSection />
        </TabsContent>
        <TabsContent value="routing" className="min-w-0">
          <RoutingSection />
        </TabsContent>
        <TabsContent value="outages" className="min-w-0">
          <OutagesSection />
        </TabsContent>
        <TabsContent value="coverage" className="min-w-0">
          <CoverageSection />
        </TabsContent>
        <TabsContent value="sources" className="min-w-0">
          <NetworkSourcesPanel />
        </TabsContent>
        <TabsContent value="history" className="min-w-0">
          <HistorySection />
        </TabsContent>
        <TabsContent value="graph" className="min-w-0">
          <GraphPanel />
        </TabsContent>
      </Tabs>

      {value.city !== null ? (
        <CityDetailPanel
          cityId={value.city}
          onAddCompare={addToCompare}
          compareDisabled={
            value.compare.length >= 3 && !value.compare.includes(value.city)
          }
          isCompared={value.compare.includes(value.city)}
        />
      ) : null}

      {value.tab === 'facilities' && value.facility !== null ? (
        <FacilityDetailPanel />
      ) : null}

      {value.tab === 'routes' && value.route !== null ? (
        <RouteDetailPanel />
      ) : null}

      {value.tab === 'routing' && value.routingAsn !== null ? (
        <AsnDetailPanel asn={value.routingAsn} />
      ) : null}

      <CityCompare
        ids={value.compare}
        onClear={() => writeSearch({ ...value, compare: [] })}
      />
    </section>
  )
}
