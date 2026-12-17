import { useEffect, useId, useRef, useState, type KeyboardEvent } from 'react'
import { useNavigate } from 'react-router-dom'
import {
  Building2,
  FileText,
  History,
  Loader2,
  MapPin,
  Package,
  Radio,
  RadioTower,
  Search,
  Users,
  type LucideIcon,
} from 'lucide-react'

import { Button } from '@/components/ui/button'
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogTitle,
} from '@/components/ui/dialog'
import { Input } from '@/components/ui/input'
import { useAuth } from '@/features/auth/useAuth'
import { cn } from '@/lib/utils'
import type { SearchResponse } from '@/types/api'

import { useGlobalSearch } from './useGlobalSearch'
import {
  amateurNodeHref,
  broadcastSiteHref,
  btsSiteHref,
  equipmentHref,
  operatorHref,
  stationHref,
} from './searchLinks'
import { searchStatic } from './searchStatic'

export const SEARCH_RECENT_STORAGE_KEY = 'rf-search-recent'
export const SEARCH_RECENT_MAX = 5

interface RawOption {
  label: string
  subtitle?: string
  href?: string
  recentQuery?: string
  Icon: LucideIcon
}

interface RenderedOption extends RawOption {
  id: string
  index: number
}

interface RawGroup {
  id: string
  label: string
  options: RawOption[]
}

interface RenderedGroup {
  id: string
  label: string
  options: RenderedOption[]
}

function readRecentSearches(): string[] {
  if (typeof window === 'undefined') {
    return []
  }

  try {
    const raw = window.localStorage.getItem(SEARCH_RECENT_STORAGE_KEY)
    if (!raw) {
      return []
    }
    const parsed: unknown = JSON.parse(raw)
    if (!Array.isArray(parsed)) {
      return []
    }

    return parsed
      .filter((value): value is string => typeof value === 'string')
      .map((value) => value.trim())
      .filter((value) => value.length >= 2)
      .slice(0, SEARCH_RECENT_MAX)
  } catch {
    return []
  }
}

function persistRecentSearches(values: string[]): void {
  if (typeof window === 'undefined') {
    return
  }

  try {
    window.localStorage.setItem(SEARCH_RECENT_STORAGE_KEY, JSON.stringify(values))
  } catch {
    // Storage can be unavailable (private mode/quota); recent searches are a
    // convenience and the palette keeps working without persistence.
  }
}

function subtitleOf(...parts: Array<string | null | undefined>): string | undefined {
  const values = parts
    .map((part) => part?.trim())
    .filter((part): part is string => Boolean(part))
  return values.length > 0 ? values.join(' · ') : undefined
}

function buildApiGroups(response: SearchResponse): RawGroup[] {
  const groups: RawGroup[] = []

  if (response.stations.length > 0) {
    groups.push({
      id: 'stations',
      label: 'Stacje',
      options: response.stations.map((station) => {
        const label =
          station.station_name || station.callsign || station.id
        return {
          label,
          subtitle: subtitleOf(
            station.callsign && station.callsign !== label
              ? station.callsign
              : null,
            station.location_name,
          ),
          href: stationHref(station),
          Icon: MapPin,
        }
      }),
    })
  }

  if (response.bts_sites.length > 0) {
    groups.push({
      id: 'bts',
      label: 'BTS',
      options: response.bts_sites.map((site) => ({
        label: site.operator_name || site.site_key,
        subtitle: subtitleOf(site.site_key, site.location_name),
        href: btsSiteHref(site),
        Icon: RadioTower,
      })),
    })
  }

  if (response.operators.length > 0) {
    groups.push({
      id: 'operators',
      label: 'Operatorzy',
      options: response.operators.map((operator) => ({
        label: operator.name,
        subtitle: subtitleOf(operator.external_id, operator.region),
        href: operatorHref(operator),
        Icon: Building2,
      })),
    })
  }

  if (response.equipment.length > 0) {
    groups.push({
      id: 'equipment',
      label: 'Urządzenia',
      options: response.equipment.map((item) => ({
        label: item.entity_name,
        subtitle: subtitleOf(item.external_id, item.status),
        href: equipmentHref(item),
        Icon: Package,
      })),
    })
  }

  if (response.broadcast_sites.length > 0) {
    groups.push({
      id: 'broadcast',
      label: 'Radiofonia',
      options: response.broadcast_sites.map((result) => ({
        label: result.site.name,
        subtitle: subtitleOf(
          result.service,
          result.site.city,
          result.site.external_id,
        ),
        href: broadcastSiteHref(result),
        Icon: Radio,
      })),
    })
  }

  if (response.amateur_nodes.length > 0) {
    groups.push({
      id: 'amateur',
      label: 'Sieci amatorskie',
      options: response.amateur_nodes.map((node) => {
        const label = node.callsign || node.name || node.external_id
        return {
          label,
          subtitle: subtitleOf(
            node.name &&
              node.name !== label &&
              node.name !== node.location_text
              ? node.name
              : null,
            node.location_text,
            node.network_name,
          ),
          href: amateurNodeHref(node),
          Icon: Users,
        }
      }),
    })
  }

  return groups
}

/**
 * Register the global Ctrl+K / Cmd+K shortcut that opens the search palette.
 */
export function useSearchPaletteShortcut(onOpen: () => void): void {
  useEffect(() => {
    function handleKeyDown(event: globalThis.KeyboardEvent) {
      if (
        !(event.ctrlKey || event.metaKey) ||
        event.altKey ||
        event.shiftKey ||
        event.repeat
      ) {
        return
      }
      if (event.key.toLocaleLowerCase('pl') !== 'k') {
        return
      }
      event.preventDefault()
      onOpen()
    }

    window.addEventListener('keydown', handleKeyDown)
    return () => {
      window.removeEventListener('keydown', handleKeyDown)
    }
  }, [onOpen])
}

export interface SearchPaletteProps {
  open: boolean
  onOpenChange: (open: boolean) => void
}

export function SearchPalette({ open, onOpenChange }: SearchPaletteProps) {
  const navigate = useNavigate()
  const { user } = useAuth()
  const rawBaseId = useId()
  const baseId =
    rawBaseId.replace(/[^a-zA-Z0-9_-]/g, '') || 'search-palette'
  const listboxId = `${baseId}-results`

  const inputRef = useRef<HTMLInputElement>(null)
  const [query, setQuery] = useState('')
  const [activeIndex, setActiveIndex] = useState(0)
  const [recentSearches, setRecentSearches] =
    useState<string[]>(readRecentSearches)

  const trimmedQuery = query.trim()
  const searchActive = trimmedQuery.length >= 2
  const { data, isError, isFetching, refetch } = useGlobalSearch(query)

  const staticResults = searchStatic(query, user?.role ?? null)
  const apiError = searchActive && isError
  const response = searchActive && !apiError ? data : undefined
  const apiLoading =
    searchActive && !apiError && (isFetching || response === undefined)

  const rawGroups: RawGroup[] = []

  if (trimmedQuery.length === 0 && recentSearches.length > 0) {
    rawGroups.push({
      id: 'recent',
      label: 'Ostatnie',
      options: recentSearches.map((value) => ({
        label: value,
        recentQuery: value,
        Icon: History,
      })),
    })
  }

  if (staticResults.length > 0) {
    rawGroups.push({
      id: 'pages',
      label: 'Strony',
      options: staticResults.map((item) => ({
        label: item.label,
        href: item.to,
        Icon: FileText,
      })),
    })
  }

  if (response) {
    rawGroups.push(...buildApiGroups(response))
  }

  let nextIndex = 0
  const groups: RenderedGroup[] = rawGroups.map((group) => ({
    id: group.id,
    label: group.label,
    options: group.options.map((option) => ({
      ...option,
      id: `${baseId}-option-${nextIndex}`,
      index: nextIndex++,
    })),
  }))
  const flatOptions = groups.flatMap((group) => group.options)
  const clampedActiveIndex =
    flatOptions.length === 0
      ? -1
      : Math.min(Math.max(activeIndex, 0), flatOptions.length - 1)
  const activeOption =
    clampedActiveIndex >= 0 ? flatOptions[clampedActiveIndex] : undefined

  function handleOpenChange(nextOpen: boolean) {
    if (!nextOpen) {
      setQuery('')
      setActiveIndex(0)
    }
    onOpenChange(nextOpen)
  }

  function handleQueryChange(value: string) {
    setQuery(value)
    setActiveIndex(0)
  }

  function rememberSearch(value: string) {
    const next = [
      value,
      ...readRecentSearches().filter((item) => item !== value),
    ].slice(0, SEARCH_RECENT_MAX)
    persistRecentSearches(next)
    setRecentSearches(next)
  }

  function handleSelect(option: RenderedOption) {
    if (option.recentQuery !== undefined) {
      setQuery(option.recentQuery)
      setActiveIndex(0)
      inputRef.current?.focus()
      return
    }

    if (trimmedQuery.length >= 2) {
      rememberSearch(trimmedQuery)
    }

    if (option.href) {
      navigate(option.href)
    }
    handleOpenChange(false)
  }

  function handleKeyDown(event: KeyboardEvent<HTMLInputElement>) {
    const count = flatOptions.length

    if (event.key === 'ArrowDown') {
      if (count === 0) return
      event.preventDefault()
      setActiveIndex((clampedActiveIndex + 1) % count)
      return
    }

    if (event.key === 'ArrowUp') {
      if (count === 0) return
      event.preventDefault()
      setActiveIndex((clampedActiveIndex - 1 + count) % count)
      return
    }

    if (event.key === 'Home') {
      if (count === 0) return
      event.preventDefault()
      setActiveIndex(0)
      return
    }

    if (event.key === 'End') {
      if (count === 0) return
      event.preventDefault()
      setActiveIndex(count - 1)
      return
    }

    if (event.key === 'Enter') {
      if (!activeOption) return
      event.preventDefault()
      handleSelect(activeOption)
    }
  }

  return (
    <Dialog open={open} onOpenChange={handleOpenChange}>
      <DialogContent
        size="xl"
        showCloseButton
        data-testid="search-palette"
        className="[&>[data-slot=dialog-body]]:gap-0 [&>[data-slot=dialog-body]]:overflow-hidden [&>[data-slot=dialog-body]]:p-0"
        onOpenAutoFocus={(event) => {
          event.preventDefault()
          inputRef.current?.focus()
        }}
      >
        <div className="flex shrink-0 flex-col gap-2 border-b border-border p-4 pr-12">
          <DialogTitle>Wyszukiwanie globalne</DialogTitle>
          <DialogDescription>
            Szukaj stron, stacji, BTS, operatorów, urządzeń, radiofonii i sieci
            amatorskich. Skrót Ctrl+K lub Cmd+K.
          </DialogDescription>
          <div className="relative mt-1">
            <Search
              aria-hidden="true"
              className="pointer-events-none absolute top-1/2 left-3 size-4 -translate-y-1/2 text-muted-foreground"
            />
            <Input
              ref={inputRef}
              role="combobox"
              aria-label="Szukaj w portalu"
              aria-expanded={open}
              aria-controls={listboxId}
              aria-haspopup="listbox"
              aria-autocomplete="list"
              aria-activedescendant={activeOption?.id}
              type="search"
              value={query}
              onChange={(event) => handleQueryChange(event.target.value)}
              onKeyDown={handleKeyDown}
              placeholder="Szukaj stron, stacji, BTS, operatorów…"
              autoComplete="off"
              spellCheck={false}
              className="pl-9"
            />
            {apiLoading ? (
              <Loader2
                aria-hidden="true"
                className="pointer-events-none absolute top-1/2 right-3 size-4 -translate-y-1/2 animate-spin text-muted-foreground"
              />
            ) : null}
          </div>
        </div>

        <div className="min-h-0 max-h-[60dvh] flex-1 overflow-y-auto overscroll-contain p-1.5">
          {apiLoading ? (
            <div
              role="status"
              className="flex items-center gap-2 px-3 py-2 text-sm text-muted-foreground"
            >
              <Loader2 aria-hidden="true" className="size-4 animate-spin" />
              Wyszukiwanie…
            </div>
          ) : null}

          {apiError ? (
            <div
              role="alert"
              className="mx-2 my-2 flex flex-col items-start gap-2 rounded-lg border border-destructive/40 bg-destructive/10 p-3 text-sm text-destructive"
            >
              <p>Nie udało się pobrać wyników wyszukiwania.</p>
              <Button
                type="button"
                variant="outline"
                size="sm"
                onClick={() => {
                  void refetch()
                }}
              >
                Ponów
              </Button>
            </div>
          ) : null}

          {flatOptions.length > 0 ? (
            <div
              id={listboxId}
              role="listbox"
              aria-label="Wyniki wyszukiwania"
              className="flex flex-col gap-1"
            >
              {groups.map((group) => {
                const labelId = `${baseId}-group-${group.id}`
                return (
                  <div
                    key={group.id}
                    role="group"
                    aria-labelledby={labelId}
                    className="flex flex-col gap-0.5"
                  >
                    <div
                      id={labelId}
                      className="px-2 py-1 text-xs font-medium tracking-wide text-muted-foreground"
                    >
                      {group.label}
                    </div>
                    {group.options.map((option) => {
                      const active = option.index === clampedActiveIndex
                      const Icon = option.Icon
                      return (
                        <button
                          key={option.id}
                          id={option.id}
                          type="button"
                          role="option"
                          tabIndex={-1}
                          aria-selected={active}
                          data-active={active ? 'true' : 'false'}
                          onMouseDown={(event) => event.preventDefault()}
                          onMouseMove={() => {
                            if (!active) {
                              setActiveIndex(option.index)
                            }
                          }}
                          onClick={() => handleSelect(option)}
                          className={cn(
                            'pointer-coarse:min-h-11 flex w-full min-w-0 cursor-pointer items-center gap-3 rounded-lg px-3 py-2 text-left outline-none transition-colors',
                            active
                              ? 'bg-accent text-accent-foreground'
                              : 'text-foreground hover:bg-muted/60',
                          )}
                        >
                          <Icon
                            aria-hidden="true"
                            className="size-4 shrink-0 text-muted-foreground"
                          />
                          <span className="flex min-w-0 flex-1 flex-col">
                            <span className="truncate text-sm font-medium">
                              {option.label}
                            </span>
                            {option.subtitle ? (
                              <span className="truncate text-xs text-muted-foreground">
                                {option.subtitle}
                              </span>
                            ) : null}
                          </span>
                        </button>
                      )
                    })}
                  </div>
                )
              })}
            </div>
          ) : null}

          {!apiLoading && !apiError && flatOptions.length === 0 ? (
            <div
              role="status"
              className="rounded-lg border border-dashed border-border bg-muted/30 px-4 py-6 text-center text-sm text-muted-foreground"
            >
              Brak wyników
            </div>
          ) : null}
        </div>
      </DialogContent>
    </Dialog>
  )
}
