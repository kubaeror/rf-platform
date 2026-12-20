import { useMemo, useRef, useState } from 'react'
import { Link, useSearchParams } from 'react-router-dom'

import {
  DataTable,
  type DataTableColumn,
  type DataTableGroup,
} from '@/components/data/data-table'
import { EmptyState } from '@/components/data/empty-state'
import { LoadingState } from '@/components/data/loading-state'
import { QueryState } from '@/components/data/query-state'
import { StatusBadge } from '@/components/data/status-badge'
import { PageHeader } from '@/components/layout/page-header'
import { Button } from '@/components/ui/button'
import { Tabs, TabsContent, TabsList, TabsTrigger } from '@/components/ui/tabs'
import { LazyHelpDialog } from '@/features/help/LazyHelpDialog'
import { EMPTY_VALUE, formatDateTime, safeExternalUrl } from '@/lib/format'
import type { DataSourceInfo } from '@/types/api'

import {
  ABOUT_HELP,
  ABOUT_METHODOLOGY,
  ABOUT_OVERVIEW,
  ABOUT_RODO,
  ABOUT_SECTIONS,
  ABOUT_SECTION_QUERY_PARAM,
  ATTRIBUTION_ANNEX,
  DATA_REFERENCE_BANNER,
  DATA_REFERENCE_NOTICES,
  DEFAULT_ABOUT_SECTION_ID,
  NETWORK_ATTRIBUTION_ANNEX,
  WAVE7_ATTRIBUTION_ANNEX,
  dataSourceCategoryLabel,
  dataSourceFreshnessLabel,
  dataSourceStatus,
  parseAboutSection,
} from './aboutSections'
import { useDataSources } from './useDataSources'

const LINK_CLASS =
  'inline-flex max-w-full items-center rounded-sm text-sm font-medium text-primary underline underline-offset-4 outline-none hover:text-primary/80 focus-visible:ring-3 focus-visible:ring-ring/50 pointer-coarse:min-h-11 break-words [overflow-wrap:anywhere]'

function groupSourcesByCategory(
  sources: readonly DataSourceInfo[],
): DataTableGroup<DataSourceInfo>[] {
  const byCategory = new Map<string, DataSourceInfo[]>()

  for (const source of sources) {
    const group = byCategory.get(source.category)
    if (group) {
      group.push(source)
    } else {
      byCategory.set(source.category, [source])
    }
  }

  return [...byCategory.entries()].map(([category, rows]) => ({
    key: category,
    label: dataSourceCategoryLabel(category),
    rows,
    testId: `about-source-group-${category}`,
    headingTestId: `about-source-group-heading-${category}`,
    attributes: { 'data-category': category },
  }))
}

const SOURCE_COLUMNS: DataTableColumn<DataSourceInfo>[] = [
  {
    id: 'name',
    header: 'Źródło',
    mobile: 'title',
    cell: (source) => (
      <div className="flex min-w-0 flex-col gap-1">
        <span className="min-w-0 font-medium break-words">
          {source.name}
        </span>
        <code className="font-mono text-xs break-all text-muted-foreground">
          {source.key}
        </code>
      </div>
    ),
  },
  {
    id: 'status',
    header: 'Status',
    mobile: 'meta',
    cell: (source) => {
      const status = dataSourceStatus(source)

      return <StatusBadge tone={status.tone}>{status.label}</StatusBadge>
    },
  },
  {
    id: 'license',
    header: 'Licencja',
    mobile: 'body',
    cell: (source) => (
      <span className="break-words">{source.license ?? EMPTY_VALUE}</span>
    ),
  },
  {
    id: 'attribution',
    header: 'Atrybucja',
    mobile: 'body',
    cell: (source) => (
      <span className="break-words [overflow-wrap:anywhere]">
        {source.attribution ?? EMPTY_VALUE}
      </span>
    ),
  },
  {
    id: 'terms',
    header: 'Warunki',
    mobile: 'body',
    cell: (source) => {
      const href = safeExternalUrl(source.terms_url)
      if (!href) {
        return EMPTY_VALUE
      }

      return (
        <a
          href={href}
          target="_blank"
          rel="noopener noreferrer"
          aria-label={`Regulamin źródła: ${source.name}`}
          className="inline-flex max-w-full items-center rounded-sm text-sm font-medium text-primary underline underline-offset-4 outline-none hover:text-primary/80 focus-visible:ring-3 focus-visible:ring-ring/50 pointer-coarse:min-h-11 break-words [overflow-wrap:anywhere]"
        >
          Regulamin
        </a>
      )
    },
  },
  {
    id: 'freshness',
    header: 'Świeżość',
    mobile: 'body',
    cell: (source) => (
      <div className="flex min-w-0 flex-col gap-0.5">
        <span className="break-words">
          {dataSourceFreshnessLabel(source.data_freshness)}
        </span>
        <span className="text-xs text-muted-foreground">Ostatni sukces</span>
        <span className="text-xs break-words text-muted-foreground">
          {formatDateTime(source.last_success_at)}
        </span>
      </div>
    ),
  },
]

function OverviewSection() {
  return (
    <div className="flex min-w-0 flex-col gap-4">
      <h2
        id="about-overview-heading"
        className="text-lg font-semibold tracking-tight break-words"
      >
        O platformie
      </h2>

      <div className="flex min-w-0 flex-col gap-3 text-sm text-muted-foreground">
        {ABOUT_OVERVIEW.paragraphs.map((paragraph) => (
          <p key={paragraph} className="max-w-4xl break-words">
            {paragraph}
          </p>
        ))}
      </div>

      <section
        aria-labelledby="about-privacy-heading"
        className="flex min-w-0 flex-col gap-2 rounded-lg border border-border p-4"
      >
        <h3 id="about-privacy-heading" className="text-base font-semibold">
          Prywatność
        </h3>
        <ul className="list-disc space-y-1 pl-5 text-sm break-words text-muted-foreground">
          {ABOUT_OVERVIEW.privacyNotes.map((note) => (
            <li key={note}>{note}</li>
          ))}
        </ul>
      </section>

      <section
        aria-labelledby="about-shortcuts-heading"
        className="flex min-w-0 flex-col gap-2"
      >
        <h3 id="about-shortcuts-heading" className="text-base font-semibold">
          Skróty
        </h3>
        <ul className="grid min-w-0 gap-2 sm:grid-cols-2 lg:grid-cols-3">
          {ABOUT_OVERVIEW.shortcuts.map((shortcut) => (
            <li
              key={shortcut.to}
              className="flex min-w-0 flex-col gap-1 rounded-lg border border-border p-3"
            >
              <Link to={shortcut.to} className={LINK_CLASS}>
                {shortcut.label}
              </Link>
              <p className="text-xs break-words text-muted-foreground">
                {shortcut.description}
              </p>
            </li>
          ))}
        </ul>
      </section>
    </div>
  )
}

function SourcesSection() {
  const { data, isPending, isError, error, refetch } = useDataSources()
  const sources = useMemo(() => data?.sources ?? [], [data])
  const groups = useMemo(() => groupSourcesByCategory(sources), [sources])

  return (
    <div className="flex min-w-0 flex-col gap-4">
      <div className="flex min-w-0 flex-col gap-1">
        <h2
          id="about-sources-heading"
          className="text-lg font-semibold tracking-tight break-words"
        >
          Źródła i licencje
        </h2>
        <p className="max-w-3xl text-sm break-words text-muted-foreground">
          Katalog wszystkich źródeł danych platformy wraz z licencją, atrybucją,
          statusem i świeżością. Źródła wyłączone i oczekujące na zgodę
          pozostają na liście jako informacja o katalogu — ich danych nie
          udostępniamy.
        </p>
      </div>

      <div className="grid min-w-0 gap-2 md:grid-cols-2">
        {DATA_REFERENCE_NOTICES.map((notice) => (
          <div
            key={notice.id}
            role="note"
            aria-label={`${notice.scope}: ${DATA_REFERENCE_BANNER}`}
            className="min-w-0 rounded-lg border border-warning/40 bg-warning/10 p-3 text-sm"
          >
            <p className="font-medium break-words text-warning">
              {DATA_REFERENCE_BANNER}
            </p>
            <p className="mt-1 text-xs break-words text-foreground/80">
              {notice.scope}: {notice.body}
            </p>
          </div>
        ))}
      </div>

      <div
        data-testid="about-sources-panel"
        className="flex min-w-0 flex-col gap-2"
      >
        <QueryState
          isPending={isPending && data === undefined}
          isError={isError && data === undefined}
          error={error}
          onRetry={() => refetch({ throwOnError: true })}
          errorFallback="Nie udało się pobrać listy źródeł danych."
          isEmpty={!isError && data !== undefined && sources.length === 0}
          loading={<LoadingState variant="table" />}
          empty={
            <EmptyState
              title="Brak źródeł danych"
              description="Katalog źródeł danych jest pusty."
            />
          }
        >
          {data && sources.length > 0 ? (
            <DataTable
              rows={sources}
              columns={SOURCE_COLUMNS}
              groups={groups}
              rowKey={(source) => source.key}
              rowTestId={(source) => `about-source-${source.key}`}
              rowAttributes={(source) => ({
                'data-source-key': source.key,
                'data-source-status': dataSourceStatus(source).kind,
              })}
              ariaLabel="Źródła danych i licencje"
            />
          ) : null}
        </QueryState>

        {data ? (
          <p className="text-xs text-muted-foreground">
            Stan katalogu na: {formatDateTime(data.generated_at)}
          </p>
        ) : null}
      </div>

      <section
        aria-labelledby="about-attribution-annex-heading"
        className="flex min-w-0 flex-col gap-2 rounded-lg border border-border p-4"
      >
        <h3
          id="about-attribution-annex-heading"
          className="text-base font-semibold break-words"
        >
          {ATTRIBUTION_ANNEX.title}
        </h3>
        <ul className="list-disc space-y-1 pl-5 text-sm break-words [overflow-wrap:anywhere] text-muted-foreground">
          {ATTRIBUTION_ANNEX.items.map((item) => (
            <li key={item}>{item}</li>
          ))}
        </ul>
        <p className="min-w-0">
          <Link to={ATTRIBUTION_ANNEX.externalLinksTo} className={LINK_CLASS}>
            {ATTRIBUTION_ANNEX.externalLinksLabel}
          </Link>
        </p>
      </section>

      <section
        aria-labelledby="about-network-attribution-annex-heading"
        className="flex min-w-0 flex-col gap-2 rounded-lg border border-border p-4"
      >
        <h3
          id="about-network-attribution-annex-heading"
          className="text-base font-semibold break-words"
        >
          {NETWORK_ATTRIBUTION_ANNEX.title}
        </h3>
        <ul className="list-disc space-y-1 pl-5 text-sm break-words [overflow-wrap:anywhere] text-muted-foreground">
          {NETWORK_ATTRIBUTION_ANNEX.items.map((item) => (
            <li key={item}>{item}</li>
          ))}
        </ul>
      </section>

      <section
        aria-labelledby="about-wave7-attribution-annex-heading"
        className="flex min-w-0 flex-col gap-2 rounded-lg border border-border p-4"
      >
        <h3
          id="about-wave7-attribution-annex-heading"
          className="text-base font-semibold break-words"
        >
          {WAVE7_ATTRIBUTION_ANNEX.title}
        </h3>
        <ul className="list-disc space-y-1 pl-5 text-sm break-words [overflow-wrap:anywhere] text-muted-foreground">
          {WAVE7_ATTRIBUTION_ANNEX.items.map((item) => (
            <li key={item}>{item}</li>
          ))}
        </ul>
      </section>
    </div>
  )
}

function MethodologySection() {
  return (
    <div className="flex min-w-0 flex-col gap-4">
      <h2
        id="about-methodology-heading"
        className="text-lg font-semibold tracking-tight break-words"
      >
        Metodologia
      </h2>
      <div className="grid min-w-0 gap-3 md:grid-cols-2">
        {ABOUT_METHODOLOGY.map((item) => (
          <section
            key={item.id}
            aria-labelledby={`about-methodology-${item.id}`}
            className="flex min-w-0 flex-col gap-1 rounded-lg border border-border p-4"
          >
            <h3
              id={`about-methodology-${item.id}`}
              className="text-sm font-semibold break-words"
            >
              {item.title}
            </h3>
            <p className="text-sm break-words text-muted-foreground">
              {item.body}
            </p>
          </section>
        ))}
      </div>
    </div>
  )
}

function RodoSection() {
  return (
    <div className="flex min-w-0 flex-col gap-4">
      <h2
        id="about-rodo-heading"
        className="text-lg font-semibold tracking-tight break-words"
      >
        RODO i prywatność
      </h2>
      <p className="max-w-3xl text-sm break-words text-muted-foreground">
        {ABOUT_RODO.intro}
      </p>
      <div className="grid min-w-0 gap-3 md:grid-cols-2">
        {ABOUT_RODO.items.map((item) => (
          <section
            key={item.id}
            aria-labelledby={`about-rodo-${item.id}`}
            className="flex min-w-0 flex-col gap-1 rounded-lg border border-border p-4"
          >
            <h3
              id={`about-rodo-${item.id}`}
              className="text-sm font-semibold break-words"
            >
              {item.title}
            </h3>
            <p className="text-sm break-words text-muted-foreground">
              {item.body}
            </p>
          </section>
        ))}
      </div>
    </div>
  )
}

/** About, data-source licences, methodology, and RODO information page. */
export function AboutPage() {
  const [searchParams, setSearchParams] = useSearchParams()
  const [helpOpen, setHelpOpen] = useState(false)
  const [helpMounted, setHelpMounted] = useState(false)
  const helpTriggerRef = useRef<HTMLButtonElement>(null)
  const section = parseAboutSection(
    searchParams.get(ABOUT_SECTION_QUERY_PARAM),
  )

  function handleSectionChange(value: string) {
    const next = parseAboutSection(value)
    setSearchParams((current) => {
      const params = new URLSearchParams(current)
      if (next === DEFAULT_ABOUT_SECTION_ID) {
        params.delete(ABOUT_SECTION_QUERY_PARAM)
      } else {
        params.set(ABOUT_SECTION_QUERY_PARAM, next)
      }
      return params
    })
  }

  return (
    <section
      data-testid="about-page"
      aria-label="O platformie"
      className="@container flex min-w-0 flex-col gap-4"
    >
      <PageHeader
        title="O platformie"
        description="Cel platformy, katalog źródeł z licencjami i atrybucją, metodologia oraz zasady prywatności (RODO)."
      />

      <Tabs
        value={section}
        onValueChange={handleSectionChange}
        className="min-w-0 gap-4"
      >
        <TabsList
          aria-label="Sekcje strony O platformie"
          className="h-auto w-full min-w-0 max-w-full flex-wrap justify-start sm:w-fit"
        >
          {ABOUT_SECTIONS.map((item) => (
            <TabsTrigger
              key={item.id}
              value={item.id}
              className="flex-none pointer-coarse:min-h-11 pointer-coarse:min-w-11"
            >
              {item.label}
            </TabsTrigger>
          ))}
        </TabsList>

        <TabsContent value="o-platformie" className="min-w-0">
          <OverviewSection />
        </TabsContent>
        <TabsContent value="zrodla" className="min-w-0">
          <SourcesSection />
        </TabsContent>
        <TabsContent value="metodologia" className="min-w-0">
          <MethodologySection />
        </TabsContent>
        <TabsContent value="rodo" className="min-w-0">
          <RodoSection />
        </TabsContent>
      </Tabs>

      <footer
        aria-label="Pomoc i informacje"
        data-testid="about-footer"
        className="flex min-w-0 flex-col gap-3 rounded-lg border border-border bg-muted/30 p-4 sm:flex-row sm:items-center sm:justify-between"
      >
        <div className="min-w-0 space-y-1">
          <p className="text-sm font-medium break-words text-foreground">
            {ABOUT_HELP.helpLabel}
          </p>
          <p className="text-xs break-words text-muted-foreground">
            {ABOUT_HELP.helpDescription}
          </p>
        </div>
        <div className="flex min-w-0 flex-wrap gap-2">
          <Button
            ref={helpTriggerRef}
            type="button"
            variant="outline"
            size="sm"
            onClick={() => {
              setHelpMounted(true)
              setHelpOpen(true)
            }}
          >
            {ABOUT_HELP.helpLabel}
          </Button>
          <Button asChild variant="ghost" size="sm">
            <Link to={ABOUT_HELP.changelogTo}>
              {ABOUT_HELP.changelogLabel}
            </Link>
          </Button>
        </div>
      </footer>

      {helpMounted ? (
        <LazyHelpDialog
          open={helpOpen}
          onOpenChange={setHelpOpen}
          initialTab="glossary"
          onCloseAutoFocus={(event) => {
            if (helpTriggerRef.current?.isConnected) {
              event.preventDefault()
              helpTriggerRef.current.focus({ preventScroll: true })
            }
          }}
        />
      ) : null}
    </section>
  )
}
