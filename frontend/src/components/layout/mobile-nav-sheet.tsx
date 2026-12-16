import {
  Sheet,
  SheetContent,
  SheetDescription,
  SheetHeader,
  SheetTitle,
} from '@/components/ui/sheet'
import { useAuth } from '@/features/auth/useAuth'

import { SidebarNav } from './sidebar-nav'

export interface MobileNavSheetProps {
  open: boolean
  onOpenChange: (open: boolean) => void
}

export function MobileNavSheet({ open, onOpenChange }: MobileNavSheetProps) {
  const { user } = useAuth()
  const roleLabel = user?.role === 'admin' ? 'Administrator' : 'Użytkownik'

  return (
    <Sheet open={open} onOpenChange={onOpenChange}>
      <SheetContent
        side="bottom"
        className="max-h-[85dvh] gap-0 p-0"
        data-testid="mobile-nav-sheet"
      >
        <SheetHeader>
          <SheetTitle>Więcej</SheetTitle>
          <SheetDescription>
            {user
              ? `Wszystkie sekcje portalu · ${user.username} (${roleLabel})`
              : 'Wszystkie sekcje portalu'}
          </SheetDescription>
        </SheetHeader>

        <div className="min-h-0 flex-1 overflow-y-auto px-2 py-3 pb-[calc(0.75rem_+_env(safe-area-inset-bottom))]">
          <SidebarNav
            ariaLabel="Wszystkie strony"
            onNavigate={() => onOpenChange(false)}
          />
        </div>
      </SheetContent>
    </Sheet>
  )
}
