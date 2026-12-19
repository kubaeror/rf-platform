import {
  lazy,
  Suspense,
  useRef,
  useState,
  type ChangeEvent,
} from 'react'
import { Link } from 'react-router-dom'
import { toast } from 'sonner'

import { PageHeader } from '@/components/layout/page-header'
import { Button } from '@/components/ui/button'
import { Checkbox } from '@/components/ui/checkbox'
import { Field } from '@/components/ui/field'
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from '@/components/ui/select'
import { armAlertAudio } from '@/features/events/useAlertStream'
import { parseMapSearch } from '@/features/map/mapSearch'
import { usePreferencesContext } from '@/features/preferences/PreferencesProvider'
import { useSavedMapViews } from '@/features/views/useSavedViews'
import { apiErrorMessage } from '@/lib/apiErrors'
import { formatDate, formatDistanceKm, formatFrequencyHz } from '@/lib/format'
import type {
  DistanceUnit,
  FrequencyUnit,
  SavedMapView,
  UpdateUserPreferencesInput,
} from '@/types/api'

import {
  parseSettingsExport,
  serializeSettingsExport,
  settingsExportFilename,
} from './settingsExport'

const CacheSettingsDialog = lazy(() =>
  import('@/features/cache/CacheSettingsDialog').then((module) => ({
    default: module.CacheSettingsDialog,
  })),
)

const MAX_IMPORT_BYTES = 64 * 1024

const PANEL_LABELS: Record<string, string> = {
  stations: 'Stacje',
  live: 'Na żywo',
  scanner: 'Skaner',
  los: 'LOS',
}

function isFrequencyUnit(value: string): value is FrequencyUnit {
  return value === 'auto' || value === 'mhz' || value === 'ghz'
}

function isDistanceUnit(value: string): value is DistanceUnit {
  return value === 'km' || value === 'mi'
}

/** Human-readable Polish summary of a stored default map query. */
export function describeDefaultMapQuery(query: string): string[] {
  const { value } = parseMapSearch(query)
  const parts: string[] = []

  if (value.asOf) {
    parts.push(`Data: ${formatDate(value.asOf)}`)
  }
  if (value.station) {
    parts.push(`Wybrana stacja: ${value.station}`)
  }
  if (value.live) {
    const liveId =
      value.live.kind === 'sonde'
        ? value.live.serial
        : value.live.kind === 'aprs'
          ? value.live.callsign
          : value.live.id
    parts.push(`Źródło na żywo: ${liveId}`)
  }
  if (value.bts) {
    parts.push(`Wybrany BTS: ${value.bts}`)
  }
  if (value.panel) {
    parts.push(`Panel: ${PANEL_LABELS[value.panel] ?? 'otwarty'}`)
  }
  if (value.lat !== null && value.lon !== null && value.z !== null) {
    parts.push(
      `Kamera: ${value.lat.toFixed(2)}, ${value.lon.toFixed(2)} (zoom ${value.z})`,
    )
  }
  if (value.layers !== null) {
    parts.push(
      value.layers.length === 0
        ? 'Warstwy: wszystkie wyłączone'
        : `Warstwy: ${value.layers.length} aktywne`,
    )
  }
  if (value.panelClosed) {
    parts.push('Panel analizy zamknięty')
  }

  return parts.length > 0 ? parts : ['Zapisany widok mapy']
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
  window.setTimeout(() => URL.revokeObjectURL(url), 0)
}

function readFileText(file: File): Promise<string> {
  if (typeof file.text === 'function') {
    return file.text()
  }

  return new Promise((resolve, reject) => {
    const reader = new FileReader()
    reader.onerror = () => reject(reader.error ?? new Error('read failed'))
    reader.onload = () => resolve(String(reader.result ?? ''))
    reader.readAsText(file)
  })
}

/** User settings: map default, unit formats, notifications, cache, and import/export. */
export function SettingsPage() {
  const {
    preferences,
    isLoading,
    isError,
    refetch,
    updatePreferences,
  } = usePreferencesContext()
  const views = useSavedMapViews()

  const [pending, setPending] = useState<string | null>(null)
  const [saveError, setSaveError] = useState<string | null>(null)
  const [importError, setImportError] = useState<string | null>(null)
  const [cacheOpen, setCacheOpen] = useState(false)
  const fileInputRef = useRef<HTMLInputElement>(null)
  const pendingLockRef = useRef(false)

  const items = views.data?.items ?? []
  const busy = pending !== null
  const controlsDisabled = isLoading || isError || busy
  const defaultMapQuery = preferences.default_map_query
  const defaultMapParts = defaultMapQuery
    ? describeDefaultMapQuery(defaultMapQuery)
    : []

  async function updateSetting(
    key: string,
    input: UpdateUserPreferencesInput,
    successMessage?: string,
  ): Promise<boolean> {
    if (pendingLockRef.current) {
      return false
    }
    pendingLockRef.current = true
    setSaveError(null)
    setPending(key)
    try {
      await updatePreferences(input)
      if (successMessage) {
        toast.success(successMessage)
      }
      return true
    } catch (error) {
      const message = apiErrorMessage(
        error,
        'Nie udało się zapisać preferencji.',
      )
      setSaveError(message)
      toast.error(message)
      return false
    } finally {
      pendingLockRef.current = false
      setPending(null)
    }
  }

  function setSavedViewDefault(view: SavedMapView): void {
    const query = view.query.trim()
    void updateSetting(
      'map',
      { default_map_query: query || null },
      query
        ? 'Ustawiono domyślny widok mapy.'
        : 'Wyczyszczono domyślny widok mapy.',
    )
  }

  function handleExport(): void {
    if (controlsDisabled) {
      return
    }

    try {
      const blob = new Blob([serializeSettingsExport(preferences)], {
        type: 'application/json',
      })
      downloadBlob(blob, settingsExportFilename())
      toast.success('Wyeksportowano ustawienia.')
    } catch {
      toast.error('Nie udało się wyeksportować ustawień.')
    }
  }

  async function handleImportFile(
    event: ChangeEvent<HTMLInputElement>,
  ): Promise<void> {
    const input = event.currentTarget
    const file = input.files?.[0] ?? null
    input.value = ''
    if (!file) {
      return
    }

    if (pendingLockRef.current || isLoading || isError) {
      return
    }

    setImportError(null)
    setSaveError(null)

    if (file.size > MAX_IMPORT_BYTES) {
      setImportError('Plik ustawień jest zbyt duży.')
      return
    }

    let text: string
    try {
      text = await readFileText(file)
    } catch {
      setImportError('Nie udało się odczytać pliku ustawień.')
      return
    }

    const parsed = parseSettingsExport(text)
    if (!parsed.ok) {
      setImportError(parsed.error)
      return
    }

    if (pendingLockRef.current) {
      return
    }
    pendingLockRef.current = true
    setPending('import')
    try {
      await updatePreferences(parsed.preferences)
      toast.success('Zaimportowano ustawienia.')
    } catch (error) {
      const message = apiErrorMessage(
        error,
        'Nie udało się zapisać zaimportowanych ustawień.',
      )
      setImportError(message)
      toast.error(message)
    } finally {
      pendingLockRef.current = false
      setPending(null)
    }
  }

  return (
    <section
      data-testid="settings-page"
      aria-label="Ustawienia"
      className="@container flex min-w-0 flex-col gap-4"
    >
      <PageHeader
        title="Ustawienia"
        description="Domyślny widok mapy, jednostki, powiadomienia, dane lokalne oraz kopia zapasowa ustawień konta."
      />

      {isError ? (
        <div
          data-testid="settings-preferences-error"
          role="alert"
          className="flex min-w-0 flex-col gap-2 rounded-xl border border-destructive/40 bg-destructive/10 p-3 text-sm text-destructive"
        >
          <p className="break-words">
            Nie udało się pobrać preferencji. Pokazuję wartości domyślne.
          </p>
          <Button
            type="button"
            variant="outline"
            size="sm"
            className="w-fit pointer-coarse:min-h-11"
            onClick={() => void refetch()}
          >
            Spróbuj ponownie
          </Button>
        </div>
      ) : null}

      {saveError ? (
        <p
          data-testid="settings-save-error"
          role="alert"
          className="rounded-xl border border-destructive/40 bg-destructive/10 p-3 text-sm break-words text-destructive"
        >
          {saveError}
        </p>
      ) : null}

      {isLoading ? (
        <p role="status" className="sr-only">
          Ładowanie preferencji…
        </p>
      ) : null}

      <div className="grid min-w-0 gap-4 xl:grid-cols-2">
        <section
          aria-labelledby="settings-map-heading"
          className="flex min-w-0 flex-col gap-3 rounded-xl border border-border bg-card p-4"
        >
          <h2
            id="settings-map-heading"
            className="text-base font-semibold break-words"
          >
            Mapa
          </h2>

          <div className="flex min-w-0 flex-col gap-1">
            <p className="text-xs text-muted-foreground">
              Domyślny widok mapy
            </p>
            {defaultMapQuery ? (
              <>
                <span
                  data-testid="settings-default-map-description"
                  className="text-sm break-words"
                >
                  {defaultMapParts.join(' · ')}
                </span>
                <code
                  data-testid="settings-default-map-query"
                  className="rounded-md bg-muted px-2 py-1 font-mono text-xs break-all text-muted-foreground"
                >
                  {defaultMapQuery}
                </code>
              </>
            ) : (
              <p className="text-sm break-words">
                Brak — otwiera mapę domyślną
              </p>
            )}
          </div>

          <div className="flex min-w-0 flex-wrap gap-2">
            <Button
              asChild
              variant="outline"
              size="sm"
              className="pointer-coarse:min-h-11"
            >
              <Link to="/map">Ustaw z bieżącego widoku</Link>
            </Button>
            <Button
              type="button"
              variant="outline"
              size="sm"
              className="pointer-coarse:min-h-11"
              disabled={!defaultMapQuery || controlsDisabled}
              onClick={() =>
                void updateSetting(
                  'map',
                  { default_map_query: null },
                  'Wyczyszczono domyślny widok mapy.',
                )
              }
            >
              Wyczyść
            </Button>
          </div>

          <p className="text-xs break-words text-muted-foreground">
            Aby zapisać bieżący widok mapy, otwórz mapę i wybierz „Ustaw jako
            domyślny widok mapy” w menu „Widoki”.
          </p>

          <div className="flex min-w-0 flex-col gap-2 border-t border-border pt-3">
            <h3 className="text-sm font-semibold break-words">
              Zapisane widoki mapy
            </h3>

            {views.isPending && !views.data ? (
              <p
                role="status"
                className="text-xs text-muted-foreground"
              >
                Ładowanie zapisanych widoków…
              </p>
            ) : views.isError && !views.data ? (
              <div className="flex min-w-0 flex-col gap-2">
                <p role="alert" className="text-xs break-words text-destructive">
                  Nie udało się pobrać zapisanych widoków.
                </p>
                <Button
                  type="button"
                  variant="outline"
                  size="sm"
                  className="w-fit pointer-coarse:min-h-11"
                  disabled={views.isFetching}
                  onClick={() => {
                    void views
                      .refetch({ throwOnError: true })
                      .catch(() => undefined)
                  }}
                >
                  Spróbuj ponownie
                </Button>
              </div>
            ) : items.length === 0 ? (
              <p className="text-xs break-words text-muted-foreground">
                Brak zapisanych widoków mapy.
              </p>
            ) : (
              <ul className="flex min-w-0 flex-col gap-2">
                {items.map((view) => (
                  <li
                    key={view.id}
                    className="flex min-w-0 flex-wrap items-center justify-between gap-2 rounded-lg border border-border p-2"
                  >
                    <span className="min-w-0 text-sm break-words">
                      {view.name}
                    </span>
                    <Button
                      type="button"
                      variant="outline"
                      size="sm"
                      className="pointer-coarse:min-h-11"
                      aria-label={`Ustaw jako domyślny widok: ${view.name}`}
                      disabled={controlsDisabled}
                      onClick={() => setSavedViewDefault(view)}
                    >
                      Ustaw jako domyślny
                    </Button>
                  </li>
                ))}
              </ul>
            )}
          </div>
        </section>

        <section
          aria-labelledby="settings-units-heading"
          className="flex min-w-0 flex-col gap-3 rounded-xl border border-border bg-card p-4"
        >
          <h2
            id="settings-units-heading"
            className="text-base font-semibold break-words"
          >
            Jednostki i format
          </h2>

          <div className="grid min-w-0 gap-3 sm:grid-cols-2">
            <Field
              id="settings-frequency-unit"
              label="Jednostka częstotliwości"
              hint="Automatycznie zachowuje dotychczasowy format MHz."
              className="min-w-0"
            >
              {({ id, ...controlProps }) => (
                <Select
                  value={preferences.frequency_unit}
                  disabled={controlsDisabled}
                  onValueChange={(value) => {
                    if (
                      !isFrequencyUnit(value) ||
                      value === preferences.frequency_unit
                    ) {
                      return
                    }
                    void updateSetting('frequency', {
                      frequency_unit: value,
                    })
                  }}
                >
                  <SelectTrigger
                    id={id}
                    {...controlProps}
                    className="pointer-coarse:min-h-11 w-full min-w-0"
                  >
                    <SelectValue />
                  </SelectTrigger>
                  <SelectContent>
                    <SelectItem value="auto">Automatycznie</SelectItem>
                    <SelectItem value="mhz">MHz</SelectItem>
                    <SelectItem value="ghz">GHz</SelectItem>
                  </SelectContent>
                </Select>
              )}
            </Field>

            <Field
              id="settings-distance-unit"
              label="Jednostka odległości"
              hint="Kilometry (km) lub mile (mi)."
              className="min-w-0"
            >
              {({ id, ...controlProps }) => (
                <Select
                  value={preferences.distance_unit}
                  disabled={controlsDisabled}
                  onValueChange={(value) => {
                    if (
                      !isDistanceUnit(value) ||
                      value === preferences.distance_unit
                    ) {
                      return
                    }
                    void updateSetting('distance', {
                      distance_unit: value,
                    })
                  }}
                >
                  <SelectTrigger
                    id={id}
                    {...controlProps}
                    className="pointer-coarse:min-h-11 w-full min-w-0"
                  >
                    <SelectValue />
                  </SelectTrigger>
                  <SelectContent>
                    <SelectItem value="km">km</SelectItem>
                    <SelectItem value="mi">mi</SelectItem>
                  </SelectContent>
                </Select>
              )}
            </Field>
          </div>

          <dl
            data-testid="settings-units-preview"
            className="grid min-w-0 gap-2 rounded-lg border border-border bg-muted/30 p-3 text-sm"
          >
            <div className="min-w-0">
              <dt className="text-xs text-muted-foreground">
                Przykład częstotliwości
              </dt>
              <dd className="min-w-0 break-words">
                {formatFrequencyHz(145_850_000, preferences.frequency_unit)} ·{' '}
                {formatFrequencyHz(2_400_000_000, preferences.frequency_unit)}
              </dd>
            </div>
            <div className="min-w-0">
              <dt className="text-xs text-muted-foreground">
                Przykład odległości
              </dt>
              <dd className="min-w-0 break-words">
                {formatDistanceKm(10, preferences.distance_unit)} ·{' '}
                {formatDistanceKm(252.2, preferences.distance_unit)}
              </dd>
            </div>
          </dl>
        </section>

        <section
          aria-labelledby="settings-notifications-heading"
          className="flex min-w-0 flex-col gap-3 rounded-xl border border-border bg-card p-4"
        >
          <h2
            id="settings-notifications-heading"
            className="text-base font-semibold break-words"
          >
            Powiadomienia
          </h2>

          <div className="flex min-w-0 flex-col gap-3 sm:flex-row sm:flex-wrap sm:gap-6">
            <Checkbox
              id="settings-pref-toast-enabled"
              label="Pokazuj powiadomienia toast"
              checked={preferences.toast_enabled}
              disabled={controlsDisabled}
              onCheckedChange={(checked) => {
                void updateSetting('toast', { toast_enabled: checked })
              }}
            />
            <Checkbox
              id="settings-pref-sound-enabled"
              label="Dźwięk nowego alertu"
              checked={preferences.sound_enabled}
              disabled={controlsDisabled}
              onCheckedChange={(checked) => {
                if (checked) {
                  armAlertAudio()
                }
                void updateSetting('sound', { sound_enabled: checked })
              }}
            />
          </div>

          <p className="text-xs break-words text-muted-foreground">
            Te same preferencje działają w centrum powiadomień i strumieniu
            alertów na żywo.
          </p>

          <Button
            asChild
            variant="outline"
            size="sm"
            className="w-fit pointer-coarse:min-h-11"
          >
            <Link to="/notifications">Przejdź do powiadomień</Link>
          </Button>
        </section>

        <section
          aria-labelledby="settings-local-data-heading"
          className="flex min-w-0 flex-col gap-3 rounded-xl border border-border bg-card p-4"
        >
          <h2
            id="settings-local-data-heading"
            className="text-base font-semibold break-words"
          >
            Dane lokalne
          </h2>

          <p className="text-sm break-words text-muted-foreground">
            Sprawdź, wyczyść lub wyeksportuj odpowiedzi API zapisane w tej
            przeglądarce do pracy offline. Cache nie zawiera danych konta,
            sesji ani sekretów.
          </p>

          <div className="flex min-w-0 flex-wrap gap-2">
            <Button
              type="button"
              variant="outline"
              size="sm"
              className="pointer-coarse:min-h-11"
              onClick={() => setCacheOpen(true)}
            >
              Otwórz dane lokalne
            </Button>
            <Button
              asChild
              variant="ghost"
              size="sm"
              className="pointer-coarse:min-h-11"
            >
              <Link to="/about?sekcja=rodo">
                Dane lokalne — informacje RODO
              </Link>
            </Button>
          </div>
        </section>

        <section
          aria-labelledby="settings-backup-heading"
          className="flex min-w-0 flex-col gap-3 rounded-xl border border-border bg-card p-4 xl:col-span-2"
        >
          <h2
            id="settings-backup-heading"
            className="text-base font-semibold break-words"
          >
            Kopia ustawień
          </h2>

          <p className="text-sm break-words text-muted-foreground">
            Eksport zapisuje plik JSON z wersją formatu i pięcioma
            preferencjami: powiadomieniami, domyślnym widokiem mapy oraz
            jednostkami. Plik nie zawiera identyfikatorów konta, haseł, sesji
            ani tokenów. Import waliduje wersję, typy, enumy i dozwolone
            parametry mapy, a następnie zapisuje ustawienia przez API.
          </p>

          <div className="flex min-w-0 flex-wrap items-center gap-2">
            <Button
              type="button"
              variant="outline"
              size="sm"
              className="pointer-coarse:min-h-11"
              disabled={controlsDisabled}
              onClick={handleExport}
            >
              Eksportuj ustawienia
            </Button>
            <Button
              type="button"
              variant="outline"
              size="sm"
              className="pointer-coarse:min-h-11"
              disabled={controlsDisabled}
              aria-busy={pending === 'import' || undefined}
              onClick={() => fileInputRef.current?.click()}
            >
              {pending === 'import' ? 'Importowanie…' : 'Importuj ustawienia'}
            </Button>
            <input
              ref={fileInputRef}
              id="settings-import-file"
              type="file"
              accept=".json,application/json"
              aria-label="Plik ustawień JSON"
              className="sr-only"
              disabled={controlsDisabled}
              onChange={(event) => void handleImportFile(event)}
            />
          </div>

          {importError ? (
            <p
              role="alert"
              data-testid="settings-import-error"
              className="rounded-lg border border-destructive/40 bg-destructive/10 p-2 text-sm break-words text-destructive"
            >
              {importError}
            </p>
          ) : null}
        </section>
      </div>

      {cacheOpen ? (
        <Suspense fallback={null}>
          <CacheSettingsDialog open={cacheOpen} onOpenChange={setCacheOpen} />
        </Suspense>
      ) : null}
    </section>
  )
}
