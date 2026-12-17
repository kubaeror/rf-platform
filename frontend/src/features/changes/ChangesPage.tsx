import { useCallback, useEffect, useMemo } from 'react'
import { useLocation, useNavigate } from 'react-router-dom'

import { PageHeader } from '@/components/layout/page-header'
import { Tabs, TabsContent, TabsList, TabsTrigger } from '@/components/ui/tabs'

import { BtsEventsTab } from './BtsEventsTab'
import { StationDiffTab } from './StationDiffTab'
import {
  buildChangesSearch,
  emptyChangesSearch,
  parseChangesSearch,
  type ChangesSearch,
  type ChangesTab,
} from './changesSearch'

/**
 * `/changes` time-analytics page: historical station diff and BTS event feed
 * as two URL-owned tabs. Unknown/invalid query params are canonicalized once
 * with replace so shareable URLs always parse back to the visible state.
 */
export function ChangesPage() {
  const location = useLocation()
  const navigate = useNavigate()

  const parsed = useMemo(
    () => parseChangesSearch(location.search),
    [location.search],
  )
  const value = parsed.value

  const writeSearch = useCallback(
    (next: ChangesSearch) => {
      const search = buildChangesSearch(next).toString()
      navigate(
        {
          pathname: location.pathname,
          search: search ? `?${search}` : '',
          hash: location.hash,
        },
        { replace: true },
      )
    },
    [location.hash, location.pathname, navigate],
  )

  useEffect(() => {
    const canonical = buildChangesSearch(value).toString()
    const current = location.search.startsWith('?')
      ? location.search.slice(1)
      : location.search

    if (canonical === current && parsed.invalidKeys.length === 0) {
      return
    }

    navigate(
      {
        pathname: location.pathname,
        search: canonical ? `?${canonical}` : '',
        hash: location.hash,
      },
      { replace: true },
    )
  }, [
    location.hash,
    location.pathname,
    location.search,
    navigate,
    parsed.invalidKeys,
    value,
  ])

  function handleTabChange(nextValue: string) {
    const nextTab: ChangesTab = nextValue === 'bts' ? 'bts' : 'stations'
    if (nextTab === value.tab) {
      return
    }

    writeSearch({ ...emptyChangesSearch(), tab: nextTab, page: 1 })
  }

  return (
    <section
      data-testid="changes-page"
      aria-label="Zmiany"
      className="flex min-w-0 flex-col gap-4"
    >
      <PageHeader
        title="Zmiany"
        description="Historia zmian danych: różnice migawek stacji między wybranymi datami oraz zdarzenia katalogu BTS."
      />

      <Tabs
        value={value.tab}
        onValueChange={handleTabChange}
        className="min-w-0 gap-4"
      >
        <TabsList
          aria-label="Zakres zmian"
          className="h-auto w-full min-w-0 max-w-full flex-wrap justify-start sm:w-fit"
        >
          <TabsTrigger
            value="stations"
            className="flex-none pointer-coarse:min-h-11 pointer-coarse:min-w-11"
          >
            Stacje
          </TabsTrigger>
          <TabsTrigger
            value="bts"
            className="flex-none pointer-coarse:min-h-11 pointer-coarse:min-w-11"
          >
            BTS
          </TabsTrigger>
        </TabsList>

        <TabsContent value="stations" className="min-w-0">
          <StationDiffTab
            from={value.from}
            to={value.to}
            page={value.page}
            onChange={(next) => writeSearch({ ...value, ...next })}
          />
        </TabsContent>

        <TabsContent value="bts" className="min-w-0">
          <BtsEventsTab
            eventType={value.eventType}
            siteKey={value.siteKey}
            page={value.page}
            onChange={(next) => writeSearch({ ...value, ...next })}
          />
        </TabsContent>
      </Tabs>
    </section>
  )
}
