import type { ReactNode } from 'react'

import { Card, CardContent, CardHeader, CardTitle } from '@/components/ui/card'
import { formatCount } from '@/lib/format'
import type { DataStatusCounts, DataStatusQuality } from '@/types/api'

interface SummaryCardProps {
  title: string
  value: number | null | undefined
  testId: string
  children?: ReactNode
}

function SummaryCard({ title, value, testId, children }: SummaryCardProps) {
  return (
    <Card data-testid={testId}>
      <CardHeader className="gap-1">
        <CardTitle className="text-sm font-medium text-muted-foreground">
          {title}
        </CardTitle>
        <p className="text-2xl font-semibold">{formatCount(value)}</p>
      </CardHeader>
      {children ? (
        <CardContent className="text-sm text-muted-foreground">
          {children}
        </CardContent>
      ) : null}
    </Card>
  )
}

/** Summary row counts for stations, channels, BTS sites, registry and live. */
export function DataStatusSummaryCards({ counts }: { counts: DataStatusCounts }) {
  return (
    <div
      data-testid="data-status-summary"
      className="grid gap-3 sm:grid-cols-2 xl:grid-cols-3"
    >
      <SummaryCard title="Stacje" value={counts.stations} testId="summary-stations">
        <p>Aktywne: {formatCount(counts.stations_active)}</p>
        <p>Wygasłe: {formatCount(counts.stations_expired)}</p>
        <p>Potwierdzona likwidacja: {formatCount(counts.stations_confirmed_dead)}</p>
      </SummaryCard>
      <SummaryCard title="Kanały" value={counts.channels} testId="summary-channels" />
      <SummaryCard title="BTS UKE" value={counts.bts_sites} testId="summary-bts-uke">
        <p>Wszystkie sieci: {formatCount(counts.network_sites)}</p>
      </SummaryCard>
      <SummaryCard
        title="BTS połączone"
        value={counts.bts_canonical_sites}
        testId="summary-bts-canonical"
      >
        <p>
          Dopasowane: {formatCount(counts.bts_matched_sites)} · Wymagają
          weryfikacji: {formatCount(counts.bts_ambiguous_sites)}
        </p>
      </SummaryCard>
      <SummaryCard
        title="OpenCelliD"
        value={counts.opencellid_cells}
        testId="summary-opencellid"
      >
        <p>Komórki MCC 260 (szacowane)</p>
      </SummaryCard>
      <SummaryCard title="Rejestr" value={counts.registry_entries} testId="summary-registry" />
      <SummaryCard
        title="Kanały referencyjne"
        value={counts.reference_channels}
        testId="summary-reference"
      />
      <SummaryCard
        title="Na żywo"
        value={
          counts.live_repeaters + counts.live_sondes + counts.web_sdrs
        }
        testId="summary-live"
      >
        <div className="flex flex-col gap-1">
          <p>
            Przemienniki: <span>{formatCount(counts.live_repeaters)}</span>
          </p>
          <p>
            Sondy: <span>{formatCount(counts.live_sondes)}</span>
          </p>
          <p>
            WebSDR: <span>{formatCount(counts.web_sdrs)}</span>
          </p>
        </div>
      </SummaryCard>
    </div>
  )
}

interface QualityCardProps {
  title: string
  value: number
  testId?: string
}

function QualityCard({ title, value, testId }: QualityCardProps) {
  return (
    <Card data-testid={testId}>
      <CardHeader className="gap-1">
        <CardTitle className="text-sm font-medium text-muted-foreground">
          {title}
        </CardTitle>
        <p className="text-2xl font-semibold">{formatCount(value)}</p>
      </CardHeader>
    </Card>
  )
}

/** Active-station quality tiles with an explicit scope note. */
export function DataQualityCards({ quality }: { quality: DataStatusQuality }) {
  return (
    <div data-testid="data-quality" className="flex flex-col gap-3">
      <p className="text-sm text-muted-foreground">
        Metryki jakości stacji dotyczą wyłącznie aktywnych stacji; błędy źródeł
        i importów liczone są osobno.
      </p>
      <p
        data-testid="data-quality-bts-note"
        className="text-sm text-muted-foreground"
      >
        Pozycje OpenCelliD są szacowane, a warstwa BTS połączonych zawiera dane
        CC BY-SA 4.0.
      </p>
      <div className="grid gap-3 sm:grid-cols-2 xl:grid-cols-5">
        <QualityCard
          title="Stacje bez lokalizacji"
          value={quality.stations_missing_location}
        />
        <QualityCard
          title="Stacje o nieznanej precyzji"
          value={quality.stations_unknown_precision}
        />
        <QualityCard
          title="Stacje bez kanałów"
          value={quality.stations_without_channels}
        />
        <QualityCard
          title="Źródła z błędem"
          value={quality.sources_failing}
          testId="quality-sources-failing"
        />
        <QualityCard title="Nieudane importy (7 dni)" value={quality.failed_runs_7d} />
      </div>
    </div>
  )
}
