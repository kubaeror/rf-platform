import { Star } from 'lucide-react'

import { Button } from '@/components/ui/button'
import { cn } from '@/lib/utils'
import type { FavoriteEntityType } from '@/types/api'

import { useAddFavorite, useFavorites, useRemoveFavorite } from './useFavorites'

export interface FavoriteToggleButtonProps {
  entityType: FavoriteEntityType
  entityKey: string
  label?: string
  /** Optional entity name to disambiguate the accessible name in lists. */
  ariaLabelSuffix?: string
  className?: string
}

/**
 * Star toggle for one favoritable entity. `aria-pressed` flips immediately
 * through the optimistic cache/list state, and the control is disabled while
 * its add/remove mutation is in flight.
 */
export function FavoriteToggleButton({
  entityType,
  entityKey,
  label,
  ariaLabelSuffix,
  className,
}: FavoriteToggleButtonProps) {
  const favorites = useFavorites(entityType)
  const addFavorite = useAddFavorite()
  const removeFavorite = useRemoveFavorite()

  const inList =
    favorites.data?.items.some(
      (item) =>
        item.entity_type === entityType && item.entity_key === entityKey,
    ) ?? false

  const pendingAdd =
    addFavorite.isPending &&
    addFavorite.variables?.entityType === entityType &&
    addFavorite.variables?.entityKey === entityKey
  const pendingRemove =
    removeFavorite.isPending &&
    removeFavorite.variables?.entityType === entityType &&
    removeFavorite.variables?.entityKey === entityKey
  const pending = pendingAdd || pendingRemove
  const pressed = pendingAdd ? true : pendingRemove ? false : inList
  const baseLabel = pressed ? 'Usuń z ulubionych' : 'Dodaj do ulubionych'
  const ariaLabel = ariaLabelSuffix
    ? `${baseLabel}: ${ariaLabelSuffix}`
    : baseLabel

  function handleToggle() {
    if (pressed) {
      removeFavorite.mutate({ entityType, entityKey })
    } else {
      addFavorite.mutate({ entityType, entityKey, label })
    }
  }

  return (
    <Button
      type="button"
      variant={pressed ? 'default' : 'outline'}
      size="sm"
      data-testid="favorite-toggle"
      aria-pressed={pressed}
      aria-label={ariaLabel}
      aria-busy={pending || undefined}
      disabled={pending}
      onClick={handleToggle}
      className={cn(
        'pointer-coarse:min-h-11 pointer-coarse:min-w-11',
        className,
      )}
    >
      <Star
        aria-hidden="true"
        className={cn(pressed ? 'fill-current' : undefined)}
      />
      <span className="sr-only">{ariaLabel}</span>
    </Button>
  )
}
