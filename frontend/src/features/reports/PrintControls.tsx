import { ArrowLeft, Printer } from 'lucide-react'
import { useLocation, useNavigate } from 'react-router-dom'

import { Button } from '@/components/ui/button'

export interface PrintControlsProps {
  /** Destination when the report was opened directly and has no app history. */
  fallbackTo: string
}

/**
 * Print/back controls for the standalone report pages. Hidden in print output
 * through the `rf-print-controls` rule in `index.css`.
 */
export function PrintControls({ fallbackTo }: PrintControlsProps) {
  const navigate = useNavigate()
  const location = useLocation()

  function handleBack() {
    if (location.key !== 'default') {
      navigate(-1)
      return
    }

    navigate(fallbackTo)
  }

  return (
    <div
      data-testid="print-controls"
      className="rf-print-controls flex flex-wrap items-center justify-between gap-2 print:hidden"
    >
      <Button type="button" variant="ghost" size="sm" onClick={handleBack}>
        <ArrowLeft aria-hidden="true" />
        Wróć
      </Button>
      <Button
        type="button"
        variant="outline"
        size="sm"
        onClick={() => {
          window.print()
        }}
      >
        <Printer aria-hidden="true" />
        Drukuj
      </Button>
    </div>
  )
}
