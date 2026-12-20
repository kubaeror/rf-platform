import { PageHeader } from '@/components/layout/page-header'
import {
  Tabs,
  TabsContent,
  TabsList,
  TabsTrigger,
} from '@/components/ui/tabs'

import { useAdminSearchState } from '../adminUrlState'
import { ConflictReviewPanel } from './ConflictReviewPanel'
import { CurationRulesPanel } from './CurationRulesPanel'
import { ExportPanel } from './ExportPanel'
import { ImportRunsPanel } from './ImportRunsPanel'
import { SourceHealthTable } from './SourceHealthTable'
import {
  buildNetworkAdminSearch,
  parseNetworkAdminSearch,
  type NetworkAdminTab,
} from './networkAdminSearch'

const TAB_LABELS: Record<NetworkAdminTab, string> = {
  sources: 'Źródła i świeżość',
  imports: 'Importy',
  conflicts: 'Konflikty',
  rules: 'Reguły',
  export: 'Eksport',
}

const TAB_ORDER: readonly NetworkAdminTab[] = [
  'sources',
  'imports',
  'conflicts',
  'rules',
  'export',
]

/**
 * Admin network console (`/admin/network`). The active tab is owned by the URL
 * `?tab=` parameter (`sources` by default and omitted); filters inside each tab
 * stay local.
 */
export function NetworkAdminPage() {
  const { value, writeSearch } = useAdminSearchState({
    parse: parseNetworkAdminSearch,
    build: buildNetworkAdminSearch,
  })

  return (
    <section
      data-testid="network-admin-page"
      aria-label="Dane sieci"
      className="@container flex min-w-0 flex-col gap-4"
    >
      <PageHeader
        title="Dane sieci"
        description="Jakość i świeżość źródeł sieciowych, historia importów, przegląd konfliktów z akcjami korekty, aktywne reguły oraz kontrolowany eksport CSV/GeoJSON. Widok pokazuje wyłącznie bezpieczne metadane — bez surowych danych, sekretów i PII."
      />

      <Tabs
        value={value.tab}
        onValueChange={(next) => {
          writeSearch({ tab: next as NetworkAdminTab })
        }}
        className="min-w-0"
      >
        <TabsList
          aria-label="Sekcje administracji sieci"
          className="flex w-full min-w-0 max-w-full justify-start sm:w-fit sm:justify-center"
        >
          {TAB_ORDER.map((tab) => (
            <TabsTrigger key={tab} value={tab} className="flex-none">
              {TAB_LABELS[tab]}
            </TabsTrigger>
          ))}
        </TabsList>

        <TabsContent value="sources" className="min-w-0">
          <SourceHealthTable />
        </TabsContent>
        <TabsContent value="imports" className="min-w-0">
          <ImportRunsPanel />
        </TabsContent>
        <TabsContent value="conflicts" className="min-w-0">
          <ConflictReviewPanel />
        </TabsContent>
        <TabsContent value="rules" className="min-w-0">
          <CurationRulesPanel />
        </TabsContent>
        <TabsContent value="export" className="min-w-0">
          <ExportPanel />
        </TabsContent>
      </Tabs>
    </section>
  )
}
