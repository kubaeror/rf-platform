import { useState } from 'react'

import { SearchField } from '@/components/data/search-field'

import { searchGlossary } from './glossary'

/** Searchable local glossary of RF and data terms. */
export function GlossaryTab() {
  const [query, setQuery] = useState('')
  const results = searchGlossary(query)

  return (
    <div className="flex min-w-0 flex-col gap-3">
      <SearchField
        label="Szukaj w słowniczku"
        value={query}
        onChange={setQuery}
        placeholder="Np. EIRP, Fresnel, Maidenhead…"
      />

      {results.length > 0 ? (
        <ul className="flex min-w-0 flex-col gap-2">
          {results.map((entry) => {
            const headingId = `glossary-term-${entry.id}`

            return (
              <li key={entry.id} className="min-w-0">
                <article
                  aria-labelledby={headingId}
                  className="flex min-w-0 flex-col gap-1 rounded-lg border border-border p-3"
                >
                  <h3
                    id={headingId}
                    className="text-sm font-semibold break-words text-foreground"
                  >
                    {entry.term}
                  </h3>
                  <p className="text-xs leading-relaxed break-words text-muted-foreground">
                    {entry.definition}
                  </p>
                </article>
              </li>
            )
          })}
        </ul>
      ) : (
        <div
          role="status"
          className="rounded-lg border border-dashed border-border bg-muted/30 px-4 py-6 text-center text-sm text-muted-foreground"
        >
          Brak pojęć dla podanej frazy.
        </div>
      )}
    </div>
  )
}
