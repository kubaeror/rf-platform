import { Link } from 'react-router-dom'

import { Button } from '@/components/ui/button'

export interface NotFoundProps {
  /**
   * The open-data nested 404 already has the layout's "Dane otwarte" h1, so it
   * uses h2; the top-level 404 is the page's single h1.
   */
  headingLevel?: 1 | 2
}

export function NotFound({ headingLevel = 1 }: NotFoundProps) {
  const Heading = headingLevel === 2 ? 'h2' : 'h1'

  return (
    <section
      data-testid="not-found"
      className="flex h-full flex-col items-center justify-center gap-3 p-6 text-center"
    >
      <Heading className="text-lg font-semibold">Nie znaleziono strony</Heading>
      <p className="text-sm text-muted-foreground">
        Ten adres nie istnieje lub został przeniesiony.
      </p>
      <Button asChild variant="outline">
        <Link to="/map">Wróć do mapy</Link>
      </Button>
    </section>
  )
}
