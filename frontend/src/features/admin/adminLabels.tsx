import type { ReactNode } from 'react'

import { StatusBadge, type StatusTone } from '@/components/data/status-badge'
import { EMPTY_VALUE } from '@/lib/format'
import {
  UNKNOWN_LABEL,
  isKnownLabel,
  labelOf,
  type LabelGroup,
} from '@/lib/labels'
import { cn } from '@/lib/utils'

/**
 * Polish display label for a source identifier (source type, source key or a
 * manual-import source key). Known registry codes resolve through the shared
 * label map (case-insensitively for lowercase source type keys).
 */
export function sourceIdentifierLabel(
  value: string | null | undefined,
): string {
  if (!value || !value.trim()) {
    return EMPTY_VALUE
  }

  const trimmed = value.trim()
  const upper = trimmed.toUpperCase()

  if (isKnownLabel('freshnessSource', trimmed)) {
    return labelOf('freshnessSource', trimmed)
  }
  if (isKnownLabel('freshnessSource', upper)) {
    return labelOf('freshnessSource', upper)
  }
  if (isKnownLabel('sourceType', trimmed)) {
    return labelOf('sourceType', trimmed)
  }
  if (isKnownLabel('sourceType', upper)) {
    return labelOf('sourceType', upper)
  }

  return UNKNOWN_LABEL
}

export function isKnownSourceIdentifier(
  value: string | null | undefined,
): boolean {
  if (!value || !value.trim()) {
    return false
  }

  const trimmed = value.trim()
  const upper = trimmed.toUpperCase()

  return (
    isKnownLabel('freshnessSource', trimmed) ||
    isKnownLabel('freshnessSource', upper) ||
    isKnownLabel('sourceType', trimmed) ||
    isKnownLabel('sourceType', upper)
  )
}

/** Secondary raw code text; visually muted and selectable for copying. */
export function RawCode({
  children,
  className,
}: {
  children: ReactNode
  className?: string
}) {
  return (
    <code
      className={cn(
        'min-w-0 font-mono text-xs break-all text-muted-foreground select-all',
        className,
      )}
    >
      {children}
    </code>
  )
}

/**
 * Display a source identifier with its Polish label first and the raw code as
 * copyable secondary detail.
 */
export function SourceIdentifier({
  value,
  className,
}: {
  value: string | null | undefined
  className?: string
}) {
  const raw = value?.trim() ?? ''

  if (!raw) {
    return (
      <span className={cn('text-muted-foreground', className)}>
        {EMPTY_VALUE}
      </span>
    )
  }

  const label = sourceIdentifierLabel(raw)

  return (
    <span className={cn('flex min-w-0 flex-col gap-0.5', className)}>
      <span className="min-w-0 font-medium break-words">{label}</span>
      {label !== raw ? <RawCode>{raw}</RawCode> : null}
    </span>
  )
}

/**
 * Polish enum badge using the shared label map. Unknown raw codes are kept
 * only as muted copyable secondary detail.
 */
export function AdminEnumBadge({
  group,
  value,
  tone = 'neutral',
  className,
}: {
  group: LabelGroup
  value: string | null | undefined
  tone?: StatusTone
  className?: string
}) {
  const raw = value?.trim() ?? ''

  if (!raw) {
    return (
      <span className={cn('text-muted-foreground', className)}>
        {EMPTY_VALUE}
      </span>
    )
  }

  const known = isKnownLabel(group, raw)

  return (
    <span
      className={cn(
        'inline-flex min-w-0 flex-wrap items-center gap-1',
        className,
      )}
    >
      <StatusBadge tone={tone}>{labelOf(group, raw)}</StatusBadge>
      {!known ? <RawCode>{raw}</RawCode> : null}
    </span>
  )
}

/** Human display name for a worker row (source name, else known source key). */
export function workerDisplayName(worker: {
  worker: string
  source_key: string | null
  source_name: string | null
}): string {
  if (worker.source_name?.trim()) {
    return worker.source_name.trim()
  }

  if (worker.source_key && isKnownSourceIdentifier(worker.source_key)) {
    return sourceIdentifierLabel(worker.source_key)
  }

  if (isKnownSourceIdentifier(worker.worker)) {
    return sourceIdentifierLabel(worker.worker)
  }

  return UNKNOWN_LABEL
}

export function workerDisplayCode(worker: {
  worker: string
  source_key: string | null
  source_name: string | null
}): string | null {
  const raw = worker.worker.trim()
  if (!raw) {
    return null
  }

  return raw === workerDisplayName(worker) ? null : raw
}
