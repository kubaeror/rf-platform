import { Clock, Layers, Menu, Search } from 'lucide-react'

import { Button } from '@/components/ui/button'
import { UserMenu } from './UserMenu'

export interface TopBarProps {
  isDesktop: boolean
  onOpenPanel: () => void
}

export function TopBar({ isDesktop, onOpenPanel }: TopBarProps) {
  return (
    <header
      role="banner"
      className="flex h-14 shrink-0 items-center gap-2 border-b border-border bg-card px-3 sm:px-4"
    >
      {isDesktop ? null : (
        <Button
          type="button"
          variant="ghost"
          size="icon"
          className="max-lg:min-h-11 max-lg:min-w-11"
          aria-label="Otwórz panel"
          onClick={onOpenPanel}
        >
          <Menu />
        </Button>
      )}

      <div className="flex min-w-0 items-center gap-2">
        <span
          aria-hidden="true"
          className="size-2.5 shrink-0 rounded-full bg-primary"
        />
        <h1 className="truncate text-base font-semibold tracking-tight">
          RF Platform
        </h1>
        <span className="hidden text-xs text-muted-foreground md:inline">
          Analiza widma radiowego
        </span>
      </div>

      <div className="ml-auto flex min-w-0 items-center gap-1.5 sm:gap-2">
        <Button
          type="button"
          variant="outline"
          size="sm"
          aria-label="Szukaj stacji"
          className="h-9 max-lg:min-h-11"
        >
          <Search />
          <span className="hidden md:inline">Szukaj</span>
        </Button>

        <div
          data-testid="time-travel-slot"
          className="hidden h-9 items-center gap-1.5 rounded-lg border border-border bg-background px-2.5 text-xs text-muted-foreground sm:flex"
        >
          <Clock className="size-4" aria-hidden="true" />
          <span>Czas: teraz</span>
        </div>

        <Button
          type="button"
          variant="outline"
          size="icon"
          aria-label="Warstwy"
          className="size-9 max-lg:min-h-11 max-lg:min-w-11"
        >
          <Layers />
        </Button>

        <UserMenu />
      </div>
    </header>
  )
}
