import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from '@/components/ui/table'
import { EMPTY_VALUE, formatCount, formatDateTime } from '@/lib/format'
import type { BtsSiteSummary } from '@/types/api'

import {
  btsLocationPrecisionLabel,
  btsMatchLabel,
  btsMatchVariant,
  btsNetworkTypeLabel,
  btsOperatorLabel,
  btsSourceBadges,
  btsStatusLabel,
  btsStatusVariant,
  formatBtsConfidence,
} from './bts'

/**
 * The canonical BTS list. Every row is one derived site: grouped UKE permits
 * and optional OpenCelliD observations share a single `site_key`, so the
 * source badges describe provenance rather than separate catalog entries.
 */
export function BtsTable({
  sites,
  onOpenDetails,
  onShowOnMap,
}: {
  sites: BtsSiteSummary[]
  onOpenDetails: (siteKey: string) => void
  onShowOnMap: (site: BtsSiteSummary) => void
}) {
  return (
    <div className="rounded-lg border border-border">
      <Table data-testid="bts-table" aria-label="Stacje bazowe BTS">
        <TableHeader>
          <TableRow>
            <TableHead>Operator</TableHead>
            <TableHead>Technologie</TableHead>
            <TableHead>Źródła</TableHead>
            <TableHead>Dopasowanie</TableHead>
            <TableHead>Status</TableHead>
            <TableHead>Lokalizacja</TableHead>
            <TableHead>Ostatnio widziana</TableHead>
            <TableHead className="text-right">Pewność</TableHead>
            <TableHead className="text-right">Akcje</TableHead>
          </TableRow>
        </TableHeader>
        <TableBody>
          {sites.map((site) => {
            const sourceBadges = btsSourceBadges(site)
            const canShowOnMap = site.location !== null

            return (
              <TableRow key={site.site_key} data-testid="bts-row">
                <TableCell>
                  <div className="flex max-w-64 flex-col gap-0.5 whitespace-normal">
                    <span className="font-medium">
                      {btsOperatorLabel(site.operator_key, site.operator_name)}
                    </span>
                    <span className="truncate font-mono text-xs text-muted-foreground">
                      {site.site_key}
                    </span>
                    <span className="text-xs text-muted-foreground">
                      {`Pozwolenia: ${formatCount(site.permit_count)} · Komórki: ${formatCount(site.cell_count)}`}
                    </span>
                  </div>
                </TableCell>
                <TableCell>
                  <div className="flex max-w-52 flex-wrap gap-1">
                    {site.network_types.length > 0
                      ? site.network_types.map((networkType) => (
                          <Badge key={networkType} variant="outline">
                            {btsNetworkTypeLabel(networkType)}
                          </Badge>
                        ))
                      : EMPTY_VALUE}
                  </div>
                </TableCell>
                <TableCell>
                  <div className="flex max-w-64 flex-col items-start gap-1">
                    {sourceBadges.map((badge) => (
                      <Badge key={badge} variant="secondary">
                        {badge}
                      </Badge>
                    ))}
                  </div>
                </TableCell>
                <TableCell>
                  <Badge variant={btsMatchVariant(site.match_state)}>
                    {btsMatchLabel(site.match_state)}
                  </Badge>
                </TableCell>
                <TableCell>
                  <Badge variant={btsStatusVariant(site.status)}>
                    {btsStatusLabel(site.status)}
                  </Badge>
                </TableCell>
                <TableCell>
                  <div className="flex max-w-56 flex-col gap-0.5 whitespace-normal">
                    <span>{site.location_name ?? EMPTY_VALUE}</span>
                    <span className="text-xs text-muted-foreground">
                      {btsLocationPrecisionLabel(site.location_precision)}
                    </span>
                  </div>
                </TableCell>
                <TableCell>{formatDateTime(site.last_seen_at)}</TableCell>
                <TableCell className="text-right">
                  {formatBtsConfidence(site.confidence)}
                </TableCell>
                <TableCell>
                  <div className="flex justify-end gap-2">
                    <Button
                      type="button"
                      variant="outline"
                      size="sm"
                      onClick={() => onOpenDetails(site.site_key)}
                    >
                      Szczegóły
                    </Button>
                    <Button
                      type="button"
                      variant="ghost"
                      size="sm"
                      disabled={!canShowOnMap}
                      title={
                        canShowOnMap
                          ? undefined
                          : 'Brak współrzędnych — komórka tylko w szczegółach'
                      }
                      onClick={() => onShowOnMap(site)}
                    >
                      Pokaż na mapie
                    </Button>
                  </div>
                </TableCell>
              </TableRow>
            )
          })}
        </TableBody>
      </Table>
    </div>
  )
}
