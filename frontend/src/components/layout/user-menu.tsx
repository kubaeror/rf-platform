import { lazy, Suspense, useRef, useState } from 'react'
import { useLocation, useNavigate } from 'react-router-dom'
import {
  Bell,
  ChevronDown,
  CircleHelp,
  Database,
  FileDown,
  History,
  KeyRound,
  LogOut,
  Settings,
  UserRound,
} from 'lucide-react'

import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuLabel,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu'
import { ChangePasswordDialog } from '@/features/auth/ChangePasswordDialog'
import { useAuth } from '@/features/auth/useAuth'
import { LazyHelpDialog } from '@/features/help/LazyHelpDialog'

const CacheSettingsDialog = lazy(() =>
  import('@/features/cache/CacheSettingsDialog').then((module) => ({
    default: module.CacheSettingsDialog,
  })),
)

export function UserMenu() {
  const { user, logout } = useAuth()
  const navigate = useNavigate()
  const location = useLocation()
  const [passwordOpen, setPasswordOpen] = useState(false)
  const [cacheMounted, setCacheMounted] = useState(false)
  const [cacheOpen, setCacheOpen] = useState(false)
  const [helpMounted, setHelpMounted] = useState(false)
  const [helpOpen, setHelpOpen] = useState(false)
  const userMenuTriggerRef = useRef<HTMLButtonElement>(null)

  if (!user) {
    return null
  }

  const isAdmin = user.role === 'admin'
  const roleLabel = isAdmin ? 'Administrator' : 'Użytkownik'
  const menuKey = `${location.pathname}${location.search}`

  async function handleLogout() {
    await logout()
    navigate('/login', { replace: true })
  }

  return (
    <>
      <DropdownMenu key={menuKey} modal={false}>
        <DropdownMenuTrigger asChild>
          <Button
            ref={userMenuTriggerRef}
            type="button"
            variant="ghost"
            size="sm"
            className="h-9 max-w-56 gap-1.5 px-2 pointer-coarse:min-h-11"
            aria-label={`Menu użytkownika: ${user.username}, ${roleLabel}`}
          >
            <UserRound aria-hidden="true" />
            <span className="hidden max-w-32 truncate md:inline">
              {user.username}
            </span>
            <ChevronDown
              aria-hidden="true"
              className="size-3.5 text-muted-foreground"
            />
          </Button>
        </DropdownMenuTrigger>

        <DropdownMenuContent align="end" className="w-60">
          <DropdownMenuLabel className="flex flex-col gap-1 py-2">
            <span className="truncate text-sm font-medium text-foreground">
              {user.username}
            </span>
            <Badge variant={isAdmin ? 'default' : 'secondary'} className="w-fit">
              {roleLabel}
            </Badge>
          </DropdownMenuLabel>

          <DropdownMenuSeparator />

          <DropdownMenuItem
            onSelect={() => {
              setPasswordOpen(true)
            }}
          >
            <KeyRound aria-hidden="true" />
            Zmień hasło
          </DropdownMenuItem>
          <DropdownMenuItem
            onSelect={() => {
              setCacheMounted(true)
              setCacheOpen(true)
            }}
          >
            <Database aria-hidden="true" />
            Dane lokalne
          </DropdownMenuItem>
          <DropdownMenuItem
            onSelect={() => {
              navigate('/export')
            }}
          >
            <FileDown aria-hidden="true" />
            Zrzut danych
          </DropdownMenuItem>
          <DropdownMenuItem
            onSelect={() => {
              navigate('/notifications')
            }}
          >
            <Bell aria-hidden="true" />
            Powiadomienia
          </DropdownMenuItem>
          <DropdownMenuItem
            onSelect={() => {
              navigate('/settings')
            }}
          >
            <Settings aria-hidden="true" />
            Ustawienia
          </DropdownMenuItem>
          <DropdownMenuItem
            onSelect={() => {
              setHelpMounted(true)
              setHelpOpen(true)
            }}
          >
            <CircleHelp aria-hidden="true" />
            Pomoc i skróty
          </DropdownMenuItem>
          <DropdownMenuItem
            onSelect={() => {
              navigate('/changelog')
            }}
          >
            <History aria-hidden="true" />
            Co nowego
          </DropdownMenuItem>
          <DropdownMenuItem
            variant="destructive"
            onSelect={() => {
              void handleLogout()
            }}
          >
            <LogOut aria-hidden="true" />
            Wyloguj
          </DropdownMenuItem>
        </DropdownMenuContent>
      </DropdownMenu>

      <ChangePasswordDialog
        open={passwordOpen}
        onOpenChange={setPasswordOpen}
        onCloseAutoFocus={(event) => {
          event.preventDefault()
          userMenuTriggerRef.current?.focus({ preventScroll: true })
        }}
      />

      {cacheMounted ? (
        <Suspense fallback={null}>
          <CacheSettingsDialog
            open={cacheOpen}
            onOpenChange={setCacheOpen}
            onCloseAutoFocus={(event) => {
              event.preventDefault()
              userMenuTriggerRef.current?.focus({ preventScroll: true })
            }}
          />
        </Suspense>
      ) : null}

      {helpMounted ? (
        <LazyHelpDialog
          open={helpOpen}
          onOpenChange={setHelpOpen}
          onCloseAutoFocus={(event) => {
            event.preventDefault()
            userMenuTriggerRef.current?.focus({ preventScroll: true })
          }}
        />
      ) : null}
    </>
  )
}
