import { ExternalLink } from 'lucide-react'

import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import {
  Card,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from '@/components/ui/card'
import { safeExternalUrl } from '@/lib/format'

import {
  EXTERNAL_SOURCES,
  externalStatusVariant,
  type ExternalSourceStatus,
} from './externalSources'

const STATUS_ORDER: readonly ExternalSourceStatus[] = [
  'pending',
  'deferred',
  'rejected',
]

const STATUS_LABELS: Record<ExternalSourceStatus, string> = {
  pending: 'Oczekuje na zgodę',
  deferred: 'Odroczone',
  rejected: 'Odrzucone',
  manual: 'Tylko ręcznie',
}

function countByStatus(status: ExternalSourceStatus) {
  return EXTERNAL_SOURCES.filter((source) => source.status === status).length
}

export function ExternalSourcesPage() {
  return (
    <div
      data-testid="open-data-external"
      className="flex min-w-0 flex-col gap-4"
    >
      <div className="flex min-w-0 flex-col gap-2">
        <h2 className="text-lg font-semibold tracking-tight text-foreground break-words">
          Linki zewnętrzne
        </h2>
        <p className="max-w-3xl text-sm text-muted-foreground">
          Te źródła nie są pobierane ani przechowywane. Znajdziesz tu wyłącznie
          odnośniki do oryginalnych serwisów wraz ze statusem licencyjnym, aby
          nie było wątpliwości, które dane są częścią platformy, a które
          pozostają poza nią.
        </p>
        <div className="flex flex-wrap gap-2">
          {STATUS_ORDER.map((status) => (
            <Badge key={status} variant={externalStatusVariant(status)}>
              {STATUS_LABELS[status]}: {countByStatus(status)}
            </Badge>
          ))}
        </div>
      </div>

      <div className="grid min-w-0 gap-4 md:grid-cols-2 xl:grid-cols-3">
        {EXTERNAL_SOURCES.map((source) => {
          const safeUrl = safeExternalUrl(source.url)

          return (
            <Card
              key={source.name}
              data-testid="external-source-card"
              className="min-w-0"
            >
              <CardHeader>
                <div className="flex min-w-0 flex-wrap items-start justify-between gap-2">
                  <div className="flex min-w-0 flex-col gap-1">
                    <CardTitle className="break-words">
                      {source.name}
                    </CardTitle>
                    <p className="text-xs break-words text-muted-foreground">
                      {source.scope}
                    </p>
                  </div>
                  <Badge
                    variant={externalStatusVariant(source.status)}
                    data-testid="external-source-status"
                  >
                    {source.statusLabel}
                  </Badge>
                </div>
                <CardDescription>{source.description}</CardDescription>
              </CardHeader>
              <CardContent className="flex flex-1 flex-col justify-between gap-4">
                <p className="text-sm break-words text-muted-foreground">
                  {source.reason}
                </p>
                {safeUrl ? (
                  <Button asChild variant="outline" className="w-fit max-w-full">
                    <a
                      href={safeUrl}
                      target="_blank"
                      rel="noopener noreferrer"
                      aria-label={`Otwórz ${source.name} w nowej karcie`}
                    >
                      Otwórz {source.name}
                      <ExternalLink aria-hidden="true" />
                    </a>
                  </Button>
                ) : (
                  <p className="text-xs break-words text-muted-foreground">
                    Adres źródła jest niedostępny.
                  </p>
                )}
              </CardContent>
            </Card>
          )
        })}
      </div>

      <p className="text-xs text-muted-foreground">
        Odnośnik zewnętrzny nie oznacza zgody na ponowne wykorzystanie danych.
        Włączenie któregokolwiek z tych źródeł wymaga odrębnej decyzji
        licencyjnej i nowego planu ingestii.
      </p>
    </div>
  )
}
