import { PageHeader } from '@/components/layout/page-header'
import {
  Tabs,
  TabsContent,
  TabsList,
  TabsTrigger,
} from '@/components/ui/tabs'
import { useSectionSearch } from '@/features/open-data/useOpenDataSearch'

import { CityCompare } from './CityCompare'
import { CityDetailPanel } from './CityDetailPanel'
import { CityList } from './CityList'
import { FacilityList } from './FacilityList'
import { IxpsList } from './IxpsList'
import { NetworkAnalyticsSection } from './NetworkAnalyticsSection'
import { NetworkSourcesPanel } from './NetworkSourcesPanel'
import { NETWORK_TABS, networkSearchCodec, type NetworkTab } from './networkSearch'

const TAB_LABELS: Record<NetworkTab, string> = {
  cities: 'Miasta',
  facilities: 'Obiekty',
  ixps: 'IXP',
  analytics: 'Analityka',
  sources: 'Źródła',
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
        description="Miasta, obiekty infrastruktury, punkty wymiany ruchu (IXP), deklarowana pojemność portów i źródła danych sieciowych."
      />

      <Tabs
        value={value.tab}
        onValueChange={(next) => {
          const tab = next as NetworkTab
          writeSearch({
            ...value,
            tab,
            type: tab === 'facilities' ? value.type : null,
            page: 1,
          })
        }}
        className="min-w-0"
      >
        <TabsList
          aria-label="Sekcje Sieci i miast"
          className="min-w-0 max-w-full"
        >
          {NETWORK_TABS.map((tab) => (
            <TabsTrigger key={tab} value={tab}>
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
        <TabsContent value="analytics" className="min-w-0">
          <NetworkAnalyticsSection />
        </TabsContent>
        <TabsContent value="sources" className="min-w-0">
          <NetworkSourcesPanel />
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

      <CityCompare
        ids={value.compare}
        onClear={() => writeSearch({ ...value, compare: [] })}
      />
    </section>
  )
}
