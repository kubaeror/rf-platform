import { useQueryClient } from '@tanstack/react-query'
import {
  Bookmark,
  BookmarkCheck,
  Layers,
  Pencil,
  Plus,
  Trash2,
} from 'lucide-react'
import { useRef, useState } from 'react'
import { useLocation, useNavigate } from 'react-router-dom'
import { toast } from 'sonner'

import { ErrorState } from '@/components/data/error-state'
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
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuGroup,
  DropdownMenuItem,
  DropdownMenuLabel,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu'
import { mapHref } from '@/features/map/mapLinks'
import { savedViewQueryFromSearch } from '@/features/map/mapSearch'
import { useMapUiSelection } from '@/features/map/MapUiProvider'
import {
  PREFERENCES_QUERY_KEY,
  useUpdatePreferences,
} from '@/features/preferences/usePreferences'
import { apiErrorMessage } from '@/lib/apiErrors'
import type { SavedMapView } from '@/types/api'

import { LAYER_PRESETS, type LayerPreset } from './mapPresets'
import { SaveViewDialog } from './SaveViewDialog'
import { useDeleteMapView, useSavedMapViews } from './useSavedViews'

function viewTarget(query: string): string {
  const trimmed = query.replace(/^\?/, '')
  return trimmed ? `/map?${trimmed}` : '/map'
}

/**
 * Saved map views and layer presets trigger for the map's top-left controls.
 * Applying a view navigates through the router so the URL bridge updates the
 * map synchronously; presets preserve the current historical `as_of` value.
 */
export function MapViewsMenu() {
  const location = useLocation()
  const navigate = useNavigate()
  const { asOf } = useMapUiSelection()
  const views = useSavedMapViews()
  const deleteView = useDeleteMapView()
  const updatePreferences = useUpdatePreferences()
  const queryClient = useQueryClient()

  const [menuOpen, setMenuOpen] = useState(false)
  const openingDialogRef = useRef(false)
  const [saveOpen, setSaveOpen] = useState(false)
  const [renameView, setRenameView] = useState<SavedMapView | null>(null)
  const [deleteTarget, setDeleteTarget] = useState<SavedMapView | null>(null)
  const [deleteError, setDeleteError] = useState<string | null>(null)
  const triggerRef = useRef<HTMLButtonElement>(null)

  function restoreTriggerFocus(event: Event) {
    event.preventDefault()
    triggerRef.current?.focus()
  }

  const savedQuery = savedViewQueryFromSearch(location.search)
  const items = views.data?.items ?? []
  const pendingDelete =
    deleteView.isPending && deleteView.variables === deleteTarget?.id

  function applyView(view: SavedMapView) {
    setMenuOpen(false)
    navigate(viewTarget(view.query))
  }

  function applyPreset(preset: LayerPreset) {
    setMenuOpen(false)
    navigate(mapHref({ layers: preset.layers, asOf }))
  }

  async function setDefaultView() {
    setMenuOpen(false)
    const query = savedViewQueryFromSearch(location.search)

    try {
      await updatePreferences.mutateAsync({
        default_map_query: query || null,
      })
      await queryClient.invalidateQueries({
        queryKey: PREFERENCES_QUERY_KEY,
        refetchType: 'none',
      })
      toast.success(
        query
          ? 'Ustawiono domyślny widok mapy.'
          : 'Wyczyszczono domyślny widok mapy.',
      )
    } catch (error) {
      toast.error(
        apiErrorMessage(
          error,
          'Nie udało się ustawić domyślnego widoku mapy.',
        ),
      )
    }
  }

  async function confirmDelete() {
    if (!deleteTarget) {
      return
    }

    setDeleteError(null)
    try {
      await deleteView.mutateAsync(deleteTarget.id)
      setDeleteTarget(null)
    } catch (error) {
      setDeleteError(
        apiErrorMessage(error, 'Nie udało się usunąć widoku.'),
      )
    }
  }

  return (
    <>
      <DropdownMenu open={menuOpen} onOpenChange={setMenuOpen} modal={false}>
        <DropdownMenuTrigger asChild>
          <Button
            ref={triggerRef}
            type="button"
            variant="secondary"
            size="sm"
            className="pointer-events-auto h-9 gap-1.5 rounded-full shadow-sm pointer-coarse:min-h-11"
          >
            <Bookmark aria-hidden="true" />
            <span className="sr-only sm:not-sr-only">Widoki</span>
          </Button>
        </DropdownMenuTrigger>
        <DropdownMenuContent
          align="start"
          className="w-64 max-w-[calc(100vw-1.5rem)]"
          onCloseAutoFocus={(event) => {
            if (openingDialogRef.current) {
              openingDialogRef.current = false
              event.preventDefault()
            }
          }}
        >
          <DropdownMenuLabel>Zapisane widoki</DropdownMenuLabel>

          {views.isPending && !views.data ? (
            <p
              role="status"
              className="px-1.5 py-1 text-xs text-muted-foreground"
            >
              Ładowanie widoków…
            </p>
          ) : null}

          {views.isError && !views.data ? (
            <div className="p-1">
              <ErrorState
                message="Nie udało się pobrać zapisanych widoków."
                onRetry={() => views.refetch({ throwOnError: true })}
              />
            </div>
          ) : null}

          {!views.isPending &&
          !views.isError &&
          items.length === 0 ? (
            <p className="px-1.5 py-1 text-xs text-muted-foreground">
              Brak zapisanych widoków
            </p>
          ) : null}

          {items.map((view) => (
            <DropdownMenuGroup
              key={view.id}
              data-testid="saved-view-row"
              className="flex min-w-0 items-center gap-1"
            >
              <DropdownMenuItem
                className="min-w-0 flex-1"
                onSelect={() => applyView(view)}
              >
                <span className="min-w-0 flex-1 truncate">{view.name}</span>
              </DropdownMenuItem>
              <DropdownMenuItem
                aria-label={`Zmień nazwę widoku ${view.name}`}
                className="shrink-0 px-2"
                onSelect={() => {
                  openingDialogRef.current = true
                  setMenuOpen(false)
                  setRenameView(view)
                }}
              >
                <Pencil aria-hidden="true" />
              </DropdownMenuItem>
              <DropdownMenuItem
                aria-label={`Usuń widok ${view.name}`}
                className="shrink-0 px-2"
                onSelect={() => {
                  openingDialogRef.current = true
                  setMenuOpen(false)
                  setDeleteError(null)
                  setDeleteTarget(view)
                }}
              >
                <Trash2 aria-hidden="true" />
              </DropdownMenuItem>
            </DropdownMenuGroup>
          ))}

          <DropdownMenuSeparator />
          <DropdownMenuItem
            onSelect={() => {
              openingDialogRef.current = true
              setMenuOpen(false)
              setSaveOpen(true)
            }}
          >
            <Plus aria-hidden="true" />
            Zapisz bieżący widok
          </DropdownMenuItem>
          <DropdownMenuItem
            disabled={updatePreferences.isPending}
            onSelect={() => {
              void setDefaultView()
            }}
          >
            <BookmarkCheck aria-hidden="true" />
            Ustaw jako domyślny widok mapy
          </DropdownMenuItem>

          <DropdownMenuSeparator />
          <DropdownMenuLabel>Presety warstw</DropdownMenuLabel>
          {LAYER_PRESETS.map((preset) => (
            <DropdownMenuItem
              key={preset.key}
              onSelect={() => applyPreset(preset)}
            >
              <Layers aria-hidden="true" />
              <span>{preset.label}</span>
            </DropdownMenuItem>
          ))}
        </DropdownMenuContent>
      </DropdownMenu>

      <SaveViewDialog
        open={saveOpen}
        onOpenChange={setSaveOpen}
        query={savedQuery}
        onCloseAutoFocus={restoreTriggerFocus}
      />

      <SaveViewDialog
        open={renameView !== null}
        onOpenChange={(open) => {
          if (!open) {
            setRenameView(null)
          }
        }}
        view={renameView}
        onCloseAutoFocus={restoreTriggerFocus}
      />

      <AlertDialog
        open={deleteTarget !== null}
        onOpenChange={(open) => {
          if (!open) {
            setDeleteTarget(null)
            setDeleteError(null)
          }
        }}
      >
        <AlertDialogContent onCloseAutoFocus={restoreTriggerFocus}>
          <AlertDialogHeader>
            <AlertDialogTitle>Usuń widok</AlertDialogTitle>
            <AlertDialogDescription>
              {deleteTarget
                ? `Czy na pewno usunąć widok ${deleteTarget.name}? Tej operacji nie można cofnąć.`
                : 'Tej operacji nie można cofnąć.'}
            </AlertDialogDescription>
          </AlertDialogHeader>

          {deleteError ? (
            <p
              role="alert"
              className="rounded-lg border border-destructive/40 p-2 text-sm break-words text-destructive"
            >
              {deleteError}
            </p>
          ) : null}

          <AlertDialogFooter>
            <AlertDialogCancel
              disabled={pendingDelete}
              onClick={() => {
                setDeleteTarget(null)
                setDeleteError(null)
              }}
            >
              Anuluj
            </AlertDialogCancel>
            <AlertDialogAction
              variant="destructive"
              disabled={pendingDelete}
              onClick={(event) => {
                event.preventDefault()
                void confirmDelete()
              }}
            >
              Usuń widok
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </>
  )
}
