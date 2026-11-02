import { WatchdogsPage as WatchdogsFeaturePage } from '@/features/watchdogs/WatchdogsPage'

/**
 * `/watchdogs` is available to every authenticated user; the route guard lives
 * in `App` alongside the rest of the protected shell.
 */
export function WatchdogsPage() {
  return <WatchdogsFeaturePage />
}
