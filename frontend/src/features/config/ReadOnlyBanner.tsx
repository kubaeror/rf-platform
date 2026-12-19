import { CircleAlert } from 'lucide-react'
import { Link } from 'react-router-dom'

import { useAuth } from '@/features/auth/useAuth'

import { useAppConfig } from './useAppConfig'

const BANNER_CLASS =
  'flex min-w-0 shrink-0 flex-wrap items-center justify-between gap-2 border-b border-warning/40 bg-warning/10 px-3 py-2 text-xs text-foreground sm:px-4'

const BANNER_LINK_CLASS =
  'pointer-coarse:min-h-11 inline-flex min-h-7 shrink-0 items-center rounded-md px-2 font-medium text-primary underline underline-offset-4 outline-none hover:bg-warning/15 focus-visible:ring-3 focus-visible:ring-ring/50'

/** Yellow admin-only notice shown while maintenance mode is enabled. */
export function MaintenanceBanner() {
  const { config } = useAppConfig()
  const { user } = useAuth()

  if (!config.maintenance_mode || user?.role !== 'admin') {
    return null
  }

  return (
    <div role="status" data-testid="maintenance-banner" className={BANNER_CLASS}>
      <span className="flex min-w-0 items-center gap-2">
        <CircleAlert
          aria-hidden="true"
          className="size-4 shrink-0 text-warning"
        />
        <span className="min-w-0 font-medium break-words">
          Tryb konserwacji włączony — zwykli użytkownicy nie mają dostępu do
          serwisu.
        </span>
      </span>
      <Link to="/admin/flags" className={BANNER_LINK_CLASS}>
        Flagi systemu
      </Link>
    </div>
  )
}

/**
 * Read-only mode notice. Regular users see a plain Polish warning; admins see
 * the same notice with a shortcut to `/admin/flags`.
 */
export function ReadOnlyBanner() {
  const { config } = useAppConfig()
  const { user } = useAuth()

  if (!config.read_only_mode) {
    return null
  }

  const isAdmin = user?.role === 'admin'

  return (
    <div role="status" data-testid="read-only-banner" className={BANNER_CLASS}>
      <span className="flex min-w-0 items-center gap-2">
        <CircleAlert
          aria-hidden="true"
          className="size-4 shrink-0 text-warning"
        />
        <span className="min-w-0 font-medium break-words">
          {isAdmin
            ? 'Tryb tylko do odczytu włączony — zwykli użytkownicy nie mogą zapisywać zmian.'
            : 'Tryb tylko do odczytu — zmiany są chwilowo wyłączone'}
        </span>
      </span>
      {isAdmin ? (
        <Link to="/admin/flags" className={BANNER_LINK_CLASS}>
          Flagi systemu
        </Link>
      ) : null}
    </div>
  )
}

/** Both operational banners, mounted at the top of the app and map shells. */
export function ModeBanners() {
  return (
    <>
      <MaintenanceBanner />
      <ReadOnlyBanner />
    </>
  )
}
