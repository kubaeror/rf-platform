import { Bell } from 'lucide-react'
import { useNavigate } from 'react-router-dom'

import { Button } from '@/components/ui/button'

import { useUnreadCount } from './useNotifications'

/** Header bell showing the unread notification count and opening `/notifications`. */
export function NotificationBell() {
  const navigate = useNavigate()
  const unread = useUnreadCount()
  const rawCount = unread.data?.unread ?? 0
  const count =
    Number.isFinite(rawCount) && rawCount > 0 ? Math.floor(rawCount) : 0
  const badgeText = count > 99 ? '99+' : String(count)

  return (
    <Button
      type="button"
      variant="ghost"
      size="icon"
      aria-label={`Powiadomienia: ${badgeText} (${count} nieprzeczytanych)`}
      className="relative size-9 pointer-coarse:size-11"
      onClick={() => navigate('/notifications')}
    >
      <Bell aria-hidden="true" />
      {count > 0 ? (
        <span
          data-testid="notification-badge"
          data-count={badgeText}
          aria-hidden="true"
          className="pointer-events-none absolute -top-0.5 -right-0.5 inline-flex min-w-4 items-center justify-center rounded-full bg-primary px-1 text-[10px] leading-4 font-semibold text-primary-foreground tabular-nums"
        >
          {badgeText}
        </span>
      ) : null}
    </Button>
  )
}
