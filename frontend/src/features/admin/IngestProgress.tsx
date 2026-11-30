import { Progress } from '@/components/ui/progress'
import { EMPTY_VALUE, formatCount } from '@/lib/format'
import type { IngestRunSummary } from '@/types/api'

import { ingestProgressPct } from './useIngestRuns'

type IngestProgressRun = Pick<
  IngestRunSummary,
  'source_type' | 'phase' | 'rows_total' | 'rows_processed'
>

/** Progress bar plus processed/total counts for one ingest run. */
export function IngestProgress({ run }: { run: IngestProgressRun }) {
  const label = `Postęp importu ${run.source_type}`
  const indeterminate = run.phase === 'DOWNLOAD' || run.phase === 'PARSE'

  if (indeterminate) {
    return (
      <div className="flex min-w-36 flex-col gap-1">
        <Progress indeterminate label={label} />
        <span className="text-xs text-muted-foreground">
          Przetworzono: {formatCount(run.rows_processed)}
        </span>
      </div>
    )
  }

  const percentage = ingestProgressPct(run)

  if (percentage === null) {
    return <span className="text-muted-foreground">{EMPTY_VALUE}</span>
  }

  return (
    <div className="flex min-w-36 flex-col gap-1">
      <div className="flex items-center gap-2">
        <Progress value={percentage} label={label} />
        <span className="w-10 text-right text-xs">
          {Math.round(percentage)}%
        </span>
      </div>
      <span className="text-xs text-muted-foreground">
        <span>{formatCount(run.rows_processed)}</span>
        {' / '}
        <span>{formatCount(run.rows_total)}</span>
      </span>
    </div>
  )
}
