import { Link, Outlet, useLocation, useNavigate } from 'react-router-dom'

import { PageHeader } from '@/components/layout/page-header'
import { Label } from '@/components/ui/label'
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from '@/components/ui/select'
import { cn } from '@/lib/utils'

import {
  findOpenDataSection,
  OPEN_DATA_SECTIONS,
  type OpenDataSection,
} from './sections'

function sectionFromPathname(pathname: string): OpenDataSection | undefined {
  const prefix = '/open-data/'
  if (!pathname.startsWith(prefix)) {
    return undefined
  }

  const rest = pathname.slice(prefix.length)
  const segment = rest.endsWith('/') ? rest.slice(0, -1) : rest
  if (!segment || segment.includes('/')) {
    return undefined
  }

  return findOpenDataSection(segment)
}

export function OpenDataLayout() {
  const location = useLocation()
  const navigate = useNavigate()
  const activeSection = sectionFromPathname(location.pathname)

  return (
    <section
      data-testid="open-data-page"
      aria-label="Dane otwarte"
      className="flex min-w-0 flex-col gap-4"
    >
      <PageHeader
        title="Dane otwarte"
        description="Rejestry UKE, katalog satelitów i LoRaWAN, jakość powietrza, radiofonia i telewizja cyfrowa, sieci amatorskie, dane morskie, infrastruktura sieci oraz odnośniki do źródeł zewnętrznych."
      />

      <p className="text-sm text-muted-foreground">
        <Link
          to="/bts"
          className="underline underline-offset-4 hover:text-foreground pointer-coarse:inline-flex pointer-coarse:min-h-11 pointer-coarse:items-center"
        >
          BTS — stacje bazowe UKE i OpenCelliD
        </Link>
      </p>

      <div className="grid min-w-0 gap-4 lg:grid-cols-[minmax(0,13rem)_minmax(0,1fr)] lg:gap-6">
        <nav
          aria-label="Sekcje danych otwartych"
          className="min-w-0 lg:sticky lg:top-20 lg:self-start"
        >
          <ul className="hidden min-w-0 flex-col gap-1 lg:flex">
            {OPEN_DATA_SECTIONS.map((section) => {
              const active = activeSection?.id === section.id

              return (
                <li key={section.id} className="min-w-0">
                  <Link
                    to={`/open-data/${section.id}`}
                    aria-current={active ? 'page' : undefined}
                    className={cn(
                      'pointer-coarse:min-h-11 flex min-w-0 items-center rounded-lg px-3 py-2 text-sm break-words outline-none transition-colors focus-visible:ring-3 focus-visible:ring-ring/50',
                      active
                        ? 'bg-muted font-medium text-foreground'
                        : 'text-muted-foreground hover:bg-muted/60 hover:text-foreground',
                    )}
                  >
                    {section.label}
                  </Link>
                </li>
              )
            })}
          </ul>

          <div className="min-w-0 lg:hidden">
            <Label htmlFor="open-data-section-mobile">
              Sekcja danych otwartych
            </Label>
            <Select
              value={activeSection?.id}
              onValueChange={(next) => {
                navigate(`/open-data/${next}`)
              }}
            >
              <SelectTrigger
                id="open-data-section-mobile"
                aria-label="Sekcja danych otwartych"
                className="mt-1 w-full min-w-0"
              >
                <SelectValue placeholder="Wybierz sekcję" />
              </SelectTrigger>
              <SelectContent>
                {OPEN_DATA_SECTIONS.map((section) => (
                  <SelectItem key={section.id} value={section.id}>
                    {section.label}
                  </SelectItem>
                ))}
              </SelectContent>
            </Select>
          </div>
        </nav>

        <div className="min-w-0">
          <Outlet />
        </div>
      </div>
    </section>
  )
}
