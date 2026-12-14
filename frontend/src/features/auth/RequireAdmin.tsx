import { Link, Outlet } from 'react-router-dom'

import { Button } from '@/components/ui/button'
import { useAuth } from './useAuth'

export function RequireAdmin() {
  const { user } = useAuth()

  if (user?.role !== 'admin') {
    return (
      <section
        data-testid="access-denied"
        role="alert"
        className="flex flex-1 flex-col items-center justify-center gap-3 p-6 text-center"
      >
        <h2 className="text-lg font-semibold">Brak dostępu</h2>
        <p className="text-sm text-muted-foreground">
          Nie masz uprawnień do wyświetlenia tej strony.
        </p>
        <Button asChild variant="outline">
          <Link to="/map">Wróć do mapy</Link>
        </Button>
      </section>
    )
  }

  return <Outlet />
}
