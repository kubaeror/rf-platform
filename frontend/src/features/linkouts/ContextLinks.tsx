import { ExternalLink } from 'lucide-react'

import { cn } from '@/lib/utils'

import { contextLinksForPoint } from './contextLinks'

export interface ContextLinksProps {
  lat: number | null | undefined
  lon: number | null | undefined
  zoom?: number
  heading?: string
  headingLevel?: 2 | 3 | 4
  /** Optional accessible label for the section, e.g. "Linki dla punktu A". */
  ariaLabel?: string
  className?: string
}

/**
 * „Linki zewnętrzne” section shared by station details, map feature details
 * and the measure panel. Hidden entirely when the point has no valid coords.
 */
export function ContextLinks({
  lat,
  lon,
  zoom,
  heading = 'Linki zewnętrzne',
  headingLevel = 3,
  ariaLabel,
  className,
}: ContextLinksProps) {
  const links = contextLinksForPoint({
    lat: lat ?? Number.NaN,
    lon: lon ?? Number.NaN,
    zoom,
  })

  if (links.length === 0) {
    return null
  }

  const Heading = `h${headingLevel}` as 'h2' | 'h3' | 'h4'

  return (
    <section
      data-testid="context-links"
      aria-label={ariaLabel ?? heading}
      className={cn('flex min-w-0 flex-col gap-1.5', className)}
    >
      <Heading className="text-sm font-semibold">{heading}</Heading>
      <ul className="flex min-w-0 flex-wrap gap-1.5">
        {links.map((link) => (
          <li key={link.id} className="min-w-0 max-w-full">
            <a
              href={link.url}
              target="_blank"
              rel="noopener noreferrer"
              aria-label={`${link.label} (otwiera nową kartę)`}
              className="pointer-coarse:inline-flex pointer-coarse:min-h-11 pointer-coarse:min-w-11 pointer-coarse:items-center inline-flex max-w-full items-center gap-1 rounded-md border border-border bg-background/60 px-2 py-1 text-xs break-words text-primary underline-offset-4 outline-none hover:bg-muted hover:underline focus-visible:ring-3 focus-visible:ring-ring/50 [overflow-wrap:anywhere]"
            >
              <span className="min-w-0 break-words">{link.label}</span>
              <ExternalLink aria-hidden="true" className="size-3 shrink-0" />
            </a>
          </li>
        ))}
      </ul>
    </section>
  )
}
