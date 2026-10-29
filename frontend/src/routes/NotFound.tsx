import { Link } from 'react-router-dom'

import { Button } from '@/components/ui/button'

export function NotFound() {
  return (
    <section
      data-testid="not-found"
      className="flex h-full flex-col items-center justify-center gap-3 p-6 text-center"
    >
      <h2 className="text-lg font-semibold">Nie znaleziono strony</h2>
      <p className="text-sm text-muted-foreground">
        Ten adres nie istnieje lub został przeniesiony.
      </p>
      <Button asChild variant="outline">
        <Link to="/map">Wróć do mapy</Link>
      </Button>
    </section>
  )
}
