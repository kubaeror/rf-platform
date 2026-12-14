import { useState } from 'react'
import { Link, useNavigate } from 'react-router-dom'
import {
  Activity,
  Bell,
  BellRing,
  ChevronDown,
  ChartColumn,
  Database,
  Gauge,
  KeyRound,
  LayoutDashboard,
  ListChecks,
  LogOut,
  Radio,
  RadioTower,
  Sun,
  Upload,
  UserRound,
  Users,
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

export function UserMenu() {
  const { user, logout } = useAuth()
  const navigate = useNavigate()
  const [passwordOpen, setPasswordOpen] = useState(false)

  if (!user) {
    return null
  }

  const isAdmin = user.role === 'admin'
  const roleLabel = isAdmin ? 'Administrator' : 'Użytkownik'

  async function handleLogout() {
    await logout()
    navigate('/login', { replace: true })
  }

  return (
    <>
      <DropdownMenu>
        <DropdownMenuTrigger asChild>
          <Button
            type="button"
            variant="ghost"
            size="sm"
            className="h-9 max-w-56 gap-1.5 max-lg:min-h-11"
            aria-label={`Menu użytkownika: ${user.username}, ${roleLabel}`}
          >
            <UserRound />
            <span className="truncate">{user.username}</span>
            <Badge variant={isAdmin ? 'default' : 'secondary'}>
              {roleLabel}
            </Badge>
            <ChevronDown className="size-3.5 text-muted-foreground" />
          </Button>
        </DropdownMenuTrigger>

        <DropdownMenuContent align="end" className="w-56">
          <DropdownMenuLabel>Konto</DropdownMenuLabel>

          <DropdownMenuItem asChild>
            <Link to="/analytics">
              <ChartColumn />
              Pokrycie
            </Link>
          </DropdownMenuItem>
          <DropdownMenuItem asChild>
            <Link to="/watchdogs">
              <Bell />
              Watchdogi
            </Link>
          </DropdownMenuItem>
          <DropdownMenuItem asChild>
            <Link to="/open-data">
              <Database />
              Dane otwarte
            </Link>
          </DropdownMenuItem>
          <DropdownMenuItem asChild>
            <Link to="/bts">
              <RadioTower />
              BTS
            </Link>
          </DropdownMenuItem>
          <DropdownMenuItem asChild>
            <Link to="/propagation">
              <Sun />
              Propagacja
            </Link>
          </DropdownMenuItem>

          {isAdmin ? (
            <>
              <DropdownMenuSeparator />
              <DropdownMenuLabel>Administracja</DropdownMenuLabel>
              <DropdownMenuItem asChild>
                <Link to="/admin/users">
                  <Users />
                  Użytkownicy
                </Link>
              </DropdownMenuItem>
              <DropdownMenuItem asChild>
                <Link to="/admin/data-status">
                  <Gauge />
                  Status danych
                </Link>
              </DropdownMenuItem>
              <DropdownMenuItem asChild>
                <Link to="/admin/ingest-runs">
                  <Database />
                  Historia importów
                </Link>
              </DropdownMenuItem>
              <DropdownMenuItem asChild>
                <Link to="/admin/sources">
                  <RadioTower />
                  Źródła
                </Link>
              </DropdownMenuItem>
              <DropdownMenuItem asChild>
                <Link to="/admin/workers">
                  <Activity />
                  Workery
                </Link>
              </DropdownMenuItem>
              <DropdownMenuItem asChild>
                <Link to="/admin/manual-imports">
                  <Upload />
                  Importy ręczne
                </Link>
              </DropdownMenuItem>
              <DropdownMenuItem asChild>
                <Link to="/admin/web-sdrs">
                  <Radio />
                  WebSDR
                </Link>
              </DropdownMenuItem>
              <DropdownMenuItem asChild>
                <Link to="/admin/alerts">
                  <BellRing />
                  Alerty
                </Link>
              </DropdownMenuItem>
              <DropdownMenuItem asChild>
                <Link to="/admin/bts">
                  <LayoutDashboard />
                  Przegląd BTS
                </Link>
              </DropdownMenuItem>
              <DropdownMenuItem asChild>
                <Link to="/admin/bts/quality">
                  <ChartColumn />
                  Jakość BTS
                </Link>
              </DropdownMenuItem>
              <DropdownMenuItem asChild>
                <Link to="/admin/bts/operator-aliases">
                  <RadioTower />
                  Aliasy BTS
                </Link>
              </DropdownMenuItem>
              <DropdownMenuItem asChild>
                <Link to="/admin/bts/review-queue">
                  <ListChecks />
                  Kolejka BTS
                </Link>
              </DropdownMenuItem>
            </>
          ) : null}

          <DropdownMenuSeparator />
          <DropdownMenuItem onSelect={() => setPasswordOpen(true)}>
            <KeyRound />
            Zmień hasło
          </DropdownMenuItem>
          <DropdownMenuItem
            variant="destructive"
            onSelect={() => {
              void handleLogout()
            }}
          >
            <LogOut />
            Wyloguj
          </DropdownMenuItem>
        </DropdownMenuContent>
      </DropdownMenu>

      <ChangePasswordDialog
        open={passwordOpen}
        onOpenChange={setPasswordOpen}
      />
    </>
  )
}
