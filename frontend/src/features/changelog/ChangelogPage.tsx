import { Link } from 'react-router-dom'

import { PageHeader } from '@/components/layout/page-header'
import { formatDate } from '@/lib/format'

import { CHANGELOG_ENTRIES } from './changelog'

const LINK_CLASS =
  'inline-flex max-w-full items-center rounded-sm text-sm font-medium text-primary underline underline-offset-4 outline-none hover:text-primary/80 focus-visible:ring-3 focus-visible:ring-ring/50 pointer-coarse:min-h-11 break-words [overflow-wrap:anywhere]'

/** Static Polish changelog of user-visible platform changes. */
export function ChangelogPage() {
  return (
    <section
      data-testid="changelog-page"
      aria-label="Co nowego"
      className="@container flex min-w-0 flex-col gap-4"
    >
      <PageHeader
        title="Co nowego"
        description="Najważniejsze zmiany i nowe funkcje w RF Platform — od mapy i danych po narzędzia i pomoc."
      />

      <ol className="flex min-w-0 flex-col gap-3">
        {CHANGELOG_ENTRIES.map((entry) => {
          const headingId = `changelog-entry-heading-${entry.id}`

          return (
            <li key={entry.id} className="min-w-0">
              <article
                data-testid={`changelog-entry-${entry.id}`}
                aria-labelledby={headingId}
                className="flex min-w-0 flex-col gap-3 rounded-xl border border-border bg-card p-4 text-card-foreground shadow-sm"
              >
                <header className="flex min-w-0 flex-col gap-1 sm:flex-row sm:items-baseline sm:justify-between sm:gap-3">
                  <h2
                    id={headingId}
                    className="text-base font-semibold break-words"
                  >
                    {entry.title}
                  </h2>
                  <time
                    dateTime={entry.date}
                    className="shrink-0 text-xs tabular-nums text-muted-foreground"
                  >
                    {formatDate(entry.date)}
                  </time>
                </header>

                <ul className="list-disc space-y-1 pl-5 text-sm break-words text-muted-foreground">
                  {entry.items.map((item) => (
                    <li key={item}>{item}</li>
                  ))}
                </ul>

                {entry.links && entry.links.length > 0 ? (
                  <ul
                    aria-label={`Powiązane strony: ${entry.title}`}
                    className="flex min-w-0 flex-wrap gap-x-4 gap-y-1 border-t border-border pt-2"
                  >
                    {entry.links.map((link) => (
                      <li key={link.to} className="min-w-0">
                        <Link to={link.to} className={LINK_CLASS}>
                          {link.label}
                        </Link>
                      </li>
                    ))}
                  </ul>
                ) : null}
              </article>
            </li>
          )
        })}
      </ol>
    </section>
  )
}
