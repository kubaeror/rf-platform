import { Star, Trash2 } from 'lucide-react'
import { Link } from 'react-router-dom'

import { EmptyState } from '@/components/data/empty-state'
import { LoadingState } from '@/components/data/loading-state'
import { QueryState } from '@/components/data/query-state'
import { StatusBadge } from '@/components/data/status-badge'
import { PageHeader } from '@/components/layout/page-header'
import { Button } from '@/components/ui/button'
import type { FavoriteEntityType, FavoriteItem } from '@/types/api'

import {
  FAVORITE_GROUP_LABELS,
  FAVORITE_GROUP_ORDER,
  favoriteDisplayLabel,
  favoriteHref,
  favoriteSubtitle,
  useFavorites,
  useRemoveFavorite,
} from './useFavorites'

function FavoriteRow({ item }: { item: FavoriteItem }) {
  const removeFavorite = useRemoveFavorite()
  const label = favoriteDisplayLabel(item)
  const href = favoriteHref(item)
  const subtitle = favoriteSubtitle(item)
  const pending =
    removeFavorite.isPending &&
    removeFavorite.variables?.entityType === item.entity_type &&
    removeFavorite.variables?.entityKey === item.entity_key

  return (
    <li
      data-testid="favorite-row"
      className="flex min-w-0 flex-wrap items-start justify-between gap-3 rounded-lg border border-border bg-card p-3"
    >
      <div className="flex min-w-0 flex-1 flex-col gap-0.5">
        {href ? (
          <Link
            to={href}
            className="pointer-coarse:inline-flex pointer-coarse:min-h-11 pointer-coarse:items-center w-fit max-w-full text-sm font-medium break-words text-primary underline-offset-4 outline-none hover:underline focus-visible:ring-3 focus-visible:ring-ring/50"
          >
            {label}
          </Link>
        ) : (
          <span className="text-sm font-medium break-words">{label}</span>
        )}
        {subtitle ? (
          <span className="text-xs break-words text-muted-foreground">
            {subtitle}
          </span>
        ) : null}
        {!item.available ? (
          <StatusBadge tone="warning" className="w-fit">
            Niedostępne
          </StatusBadge>
        ) : null}
      </div>
      <Button
        type="button"
        variant="outline"
        size="sm"
        disabled={pending}
        aria-busy={pending || undefined}
        aria-label={`Usuń z ulubionych: ${label}`}
        onClick={() => {
          removeFavorite.mutate({
            entityType: item.entity_type,
            entityKey: item.entity_key,
          })
        }}
      >
        <Trash2 aria-hidden="true" />
        Usuń
      </Button>
    </li>
  )
}

export function FavoritesPage() {
  const favorites = useFavorites()
  const items = favorites.data?.items ?? []

  const groups = FAVORITE_GROUP_ORDER.map((entityType: FavoriteEntityType) => ({
    entityType,
    label: FAVORITE_GROUP_LABELS[entityType],
    items: items.filter((item) => item.entity_type === entityType),
  })).filter((group) => group.items.length > 0)

  return (
    <section
      data-testid="favorites-page"
      aria-label="Ulubione"
      className="@container flex min-w-0 flex-col gap-4"
    >
      <PageHeader
        title="Ulubione"
        description="Stacje, stacje bazowe BTS, przemienniki oraz miasta, trasy, IXP, ASN, punkty lądowania i obiekty sieci zapisane do szybkiego dostępu."
        actions={
          <Button asChild variant="outline">
            <Link to="/map">Otwórz mapę</Link>
          </Button>
        }
      />

      <QueryState
        isPending={favorites.isPending}
        isError={favorites.isError}
        error={favorites.error}
        onRetry={() => favorites.refetch({ throwOnError: true })}
        errorFallback="Nie udało się pobrać ulubionych."
        isEmpty={!favorites.isError && !favorites.isPending && items.length === 0}
        loading={<LoadingState variant="cards" />}
        empty={
          <EmptyState
            title="Brak ulubionych"
            description="Dodaj stację, BTS lub przemiennik do ulubionych, a także miasto, trasę, IXP, ASN, punkt lądowania lub obiekt sieci, aby wrócić do niego jednym kliknięciem."
            action={
              <Button asChild>
                <Link to="/map">
                  <Star aria-hidden="true" />
                  Przejdź do mapy
                </Link>
              </Button>
            }
          />
        }
      >
        <div className="flex min-w-0 flex-col gap-4">
          {groups.map((group) => (
            <section
              key={group.entityType}
              aria-labelledby={`favorites-group-${group.entityType}`}
              className="flex min-w-0 flex-col gap-2"
            >
              <h2
                id={`favorites-group-${group.entityType}`}
                className="text-base font-semibold"
              >
                {group.label}
              </h2>
              <ul className="flex min-w-0 flex-col gap-2">
                {group.items.map((item) => (
                  <FavoriteRow
                    key={`${item.entity_type}:${item.entity_key}`}
                    item={item}
                  />
                ))}
              </ul>
            </section>
          ))}
        </div>
      </QueryState>
    </section>
  )
}
