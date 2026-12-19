import { useState } from 'react'
import { Loader2 } from 'lucide-react'
import { toast } from 'sonner'

import {
  AlertDialog,
  AlertDialogAction,
  AlertDialogCancel,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogTitle,
} from '@/components/ui/alert-dialog'
import { Button } from '@/components/ui/button'
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from '@/components/ui/dialog'

import { useOfflineCache } from './useOfflineCache'

export const CACHE_POLICY_DESCRIPTION =
  'Cache zawiera wyłącznie wybrane dane referencyjne: stacje, BTS, dane otwarte, live, propagację, pokrycie. Nie zapisuje konta, watchdogów, alertów, danych admina ani sesji.'

export const CACHE_UNSUPPORTED_MESSAGE =
  'Ta przeglądarka nie obsługuje lokalnego cache'

export const OFFLINE_MAP_NOTE =
  'Mapa offline niedostępna — regulamin OpenFreeMap wymaga m.in. unikalnego User-Agent aplikacji, którego przeglądarka nie pozwala ustawić; kafelki mapy nie są zapisywane offline.'

const CLEAR_ERROR = 'Nie udało się wyczyścić danych offline. Spróbuj ponownie.'
const EXPORT_ERROR =
  'Nie udało się wyeksportować lokalnego cache. Spróbuj ponownie.'
const STATS_ERROR = 'Nie udało się odczytać danych lokalnego cache.'

export interface CacheSettingsDialogProps {
  open: boolean
  onOpenChange: (open: boolean) => void
  onCloseAutoFocus?: (event: Event) => void
}

function formatBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) {
    return '0 B'
  }
  const units = ['B', 'KB', 'MB']
  let value = bytes
  let unit = 0
  while (value >= 1024 && unit < units.length - 1) {
    value /= 1024
    unit += 1
  }
  const formatted = new Intl.NumberFormat('pl-PL', {
    maximumFractionDigits: unit === 0 ? 0 : 1,
  }).format(value)
  return `${formatted} ${units[unit]}`
}

function fileDate(date: Date): string {
  const year = String(date.getFullYear())
  const month = String(date.getMonth() + 1).padStart(2, '0')
  const day = String(date.getDate()).padStart(2, '0')
  return `${year}${month}${day}`
}

function downloadBlob(blob: Blob, filename: string): void {
  const url = URL.createObjectURL(blob)
  const anchor = document.createElement('a')
  anchor.href = url
  anchor.download = filename
  anchor.rel = 'noopener'
  anchor.style.display = 'none'
  document.body.appendChild(anchor)
  anchor.click()
  anchor.remove()
  // Let the browser start the download before releasing the blob URL.
  window.setTimeout(() => URL.revokeObjectURL(url), 0)
}

/** Local cache statistics, scoped policy explanation, clearing, and JSON export. */
export function CacheSettingsDialog({
  open,
  onOpenChange,
  onCloseAutoFocus,
}: CacheSettingsDialogProps) {
  const { stats, isLoading, isError, refresh, clear, exportCache } =
    useOfflineCache(open)
  const [confirmOpen, setConfirmOpen] = useState(false)
  const [clearing, setClearing] = useState(false)
  const [exporting, setExporting] = useState(false)

  const supported = Boolean(stats?.supported)
  const hasEntries = supported && (stats?.entries ?? 0) > 0

  async function handleClear() {
    setClearing(true)
    try {
      await clear()
      toast.success('Wyczyszczono dane offline')
      setConfirmOpen(false)
    } catch {
      toast.error(CLEAR_ERROR)
    } finally {
      setClearing(false)
    }
  }

  async function handleExport() {
    if (!hasEntries) {
      return
    }
    setExporting(true)
    try {
      const payload = await exportCache()
      const blob = new Blob([JSON.stringify(payload, null, 2)], {
        type: 'application/json',
      })
      downloadBlob(blob, `rf-cache-${fileDate(new Date())}.json`)
      toast.success('Wyeksportowano cache do JSON')
    } catch {
      toast.error(EXPORT_ERROR)
    } finally {
      setExporting(false)
    }
  }

  return (
    <>
      <Dialog open={open} onOpenChange={onOpenChange}>
        <DialogContent
          size="md"
          showCloseButton={false}
          onCloseAutoFocus={onCloseAutoFocus}
        >
          <DialogHeader>
            <DialogTitle>Dane lokalne</DialogTitle>
            <DialogDescription>
              Zarządzaj odpowiedziami API zapisanymi w tej przeglądarce.
            </DialogDescription>
          </DialogHeader>

          <div className="flex min-w-0 flex-col gap-3">
            <p className="text-sm break-words text-muted-foreground">
              {CACHE_POLICY_DESCRIPTION}
            </p>

            {isLoading && !stats ? (
              <p
                role="status"
                className="flex items-center gap-2 text-sm text-muted-foreground"
              >
                <Loader2 aria-hidden="true" className="size-4 animate-spin" />
                Wczytywanie danych lokalnych…
              </p>
            ) : isError ? (
              <div
                role="alert"
                className="flex min-w-0 flex-col gap-2 rounded-lg border border-destructive/40 bg-destructive/10 p-3 text-sm text-destructive"
              >
                <p className="break-words">{STATS_ERROR}</p>
                <Button
                  type="button"
                  variant="outline"
                  size="sm"
                  onClick={() => void refresh()}
                >
                  Spróbuj ponownie
                </Button>
              </div>
            ) : stats && !stats.supported ? (
              <p
                data-testid="cache-unsupported"
                className="rounded-lg border border-border p-3 text-sm break-words text-muted-foreground"
              >
                {CACHE_UNSUPPORTED_MESSAGE}
              </p>
            ) : stats ? (
              <div
                data-testid="cache-stats"
                className="flex min-w-0 flex-col gap-1 rounded-lg border border-border p-3 text-sm"
              >
                <p>
                  Liczba wpisów:{' '}
                  <span className="font-medium">{stats.entries}</span>
                </p>
                <p>
                  Rozmiar:{' '}
                  <span className="font-medium">
                    {formatBytes(stats.bytes)}
                  </span>
                </p>
              </div>
            ) : null}

            <div className="flex min-w-0 flex-col gap-2 sm:flex-row sm:flex-wrap">
              <Button
                type="button"
                variant="outline"
                className="w-full sm:w-auto"
                disabled={!supported || clearing}
                onClick={() => setConfirmOpen(true)}
              >
                {clearing ? 'Czyszczenie…' : 'Wyczyść dane offline'}
              </Button>
              <Button
                type="button"
                variant="outline"
                className="w-full sm:w-auto"
                disabled={!hasEntries || exporting}
                onClick={() => void handleExport()}
              >
                {exporting ? 'Eksportowanie…' : 'Eksportuj cache do JSON'}
              </Button>
            </div>

            <p className="text-xs break-words text-muted-foreground">
              Eksport zapisuje wyłącznie lokalnie zacache'owane odpowiedzi API
              do pliku JSON.
            </p>

            <section
              data-testid="offline-map-note"
              aria-labelledby="offline-map-note-heading"
              className="flex min-w-0 flex-col gap-1 rounded-lg border border-border bg-muted/30 p-3"
            >
              <h3
                id="offline-map-note-heading"
                className="text-sm font-semibold break-words"
              >
                Mapa offline
              </h3>
              <p className="text-xs break-words text-muted-foreground">
                {OFFLINE_MAP_NOTE}
              </p>
            </section>
          </div>

          <DialogFooter>
            <Button
              type="button"
              variant="outline"
              onClick={() => onOpenChange(false)}
            >
              Zamknij
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>

      <AlertDialog open={confirmOpen} onOpenChange={setConfirmOpen}>
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>Wyczyść dane offline</AlertDialogTitle>
            <AlertDialogDescription>
              Usuniesz wszystkie odpowiedzi API zapisane w lokalnym cache na tym
              urządzeniu. Tej operacji nie można cofnąć.
            </AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel disabled={clearing}>Anuluj</AlertDialogCancel>
            <AlertDialogAction
              disabled={clearing}
              onClick={(event) => {
                event.preventDefault()
                void handleClear()
              }}
            >
              {clearing ? 'Czyszczenie…' : 'Wyczyść'}
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </>
  )
}
