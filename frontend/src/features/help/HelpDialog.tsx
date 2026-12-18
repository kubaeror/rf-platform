import { useState } from 'react'
import { Link } from 'react-router-dom'

import { Button } from '@/components/ui/button'
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from '@/components/ui/dialog'
import { Tabs, TabsContent, TabsList, TabsTrigger } from '@/components/ui/tabs'

import { GlossaryTab } from './GlossaryTab'
import { ShortcutsTab } from './ShortcutsTab'

export type HelpTab = 'shortcuts' | 'glossary' | 'help'

export interface HelpDialogProps {
  open: boolean
  onOpenChange: (open: boolean) => void
  initialTab?: HelpTab
  onCloseAutoFocus?: (event: Event) => void
}

interface HelpLink {
  label: string
  to: string
  description: string
}

const HELP_LINKS: readonly HelpLink[] = [
  {
    label: 'O platformie',
    to: '/about',
    description: 'Cel platformy, źródła i licencje, metodologia oraz prywatność.',
  },
  {
    label: 'RODO i prywatność',
    to: '/about?sekcja=rodo',
    description:
      'Minimalizacja danych, lokalny cache, log zapytań i zasady RODO.',
  },
  {
    label: 'Zrzut danych',
    to: '/export',
    description:
      'Eksport danych w formatach JSON, CSV, GeoJSON, KML i GPX.',
  },
  {
    label: 'Polityka eksportu danych',
    to: '/export/policy',
    description: 'Limity, bramki źródeł i zasady bezpiecznego eksportu.',
  },
  {
    label: 'Mapa',
    to: '/map',
    description:
      'Warstwy, klastry BTS, siatka Maidenhead, pomiary i podróż w czasie.',
  },
  {
    label: 'Narzędzia RF',
    to: '/tools',
    description:
      'Lokator Maidenhead, współrzędne, budżet łącza i odległości.',
  },
  {
    label: 'Co nowego',
    to: '/changelog',
    description: 'Najważniejsze zmiany i nowe funkcje w platformie.',
  },
]

const LINK_CLASS =
  'inline-flex min-w-0 items-center rounded-sm text-sm font-medium break-words text-primary underline underline-offset-4 outline-none hover:text-primary/80 focus-visible:ring-3 focus-visible:ring-ring/50 pointer-coarse:min-h-11 pointer-coarse:min-w-11 [overflow-wrap:anywhere]'

function HelpLinksTab({ onNavigate }: { onNavigate: () => void }) {
  return (
    <div className="flex min-w-0 flex-col gap-3">
      <p className="text-xs break-words text-muted-foreground">
        Skróty do najważniejszych stron i dokumentów platformy. Wybranie
        strony zamknie okno pomocy.
      </p>
      <ul className="grid min-w-0 gap-2 sm:grid-cols-2">
        {HELP_LINKS.map((link) => (
          <li
            key={link.to}
            className="flex min-w-0 flex-col gap-1 rounded-lg border border-border p-3"
          >
            <Link to={link.to} onClick={onNavigate} className={LINK_CLASS}>
              {link.label}
            </Link>
            <p className="text-xs break-words text-muted-foreground">
              {link.description}
            </p>
          </li>
        ))}
      </ul>
    </div>
  )
}

function HelpDialogTabs({
  initialTab,
  onOpenChange,
}: {
  initialTab: HelpTab
  onOpenChange: (open: boolean) => void
}) {
  const [tab, setTab] = useState<HelpTab>(initialTab)

  return (
    <Tabs
      value={tab}
      onValueChange={(value) => setTab(value as HelpTab)}
      className="min-w-0 gap-3"
    >
      <TabsList
        aria-label="Sekcje pomocy"
        className="h-auto w-full min-w-0 max-w-full flex-wrap justify-start"
      >
        <TabsTrigger
          value="shortcuts"
          className="flex-none pointer-coarse:min-h-11 pointer-coarse:min-w-11"
        >
          Skróty klawiszowe
        </TabsTrigger>
        <TabsTrigger
          value="glossary"
          className="flex-none pointer-coarse:min-h-11 pointer-coarse:min-w-11"
        >
          Słowniczek
        </TabsTrigger>
        <TabsTrigger
          value="help"
          className="flex-none pointer-coarse:min-h-11 pointer-coarse:min-w-11"
        >
          Pomoc
        </TabsTrigger>
      </TabsList>

      <TabsContent value="shortcuts" className="min-w-0">
        <ShortcutsTab />
      </TabsContent>
      <TabsContent value="glossary" className="min-w-0">
        <GlossaryTab />
      </TabsContent>
      <TabsContent value="help" className="min-w-0">
        <HelpLinksTab onNavigate={() => onOpenChange(false)} />
      </TabsContent>
    </Tabs>
  )
}

/**
 * Help dialog with keyboard shortcuts, searchable glossary, and links to the
 * main app pages. Loaded lazily by the shells and menus to keep entry chunks
 * small.
 */
export function HelpDialog({
  open,
  onOpenChange,
  initialTab = 'shortcuts',
  onCloseAutoFocus,
}: HelpDialogProps) {
  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent
        size="lg"
        showCloseButton={false}
        onCloseAutoFocus={onCloseAutoFocus}
        data-testid="help-dialog"
      >
        <DialogHeader>
          <DialogTitle>Pomoc i skróty</DialogTitle>
          <DialogDescription>
            Skróty klawiszowe, słowniczek pojęć i skróty do najważniejszych
            stron platformy.
          </DialogDescription>
        </DialogHeader>

        <HelpDialogTabs initialTab={initialTab} onOpenChange={onOpenChange} />

        <DialogFooter>
          <Button
            type="button"
            variant="outline"
            onClick={() => onOpenChange(false)}
          >
            Zamknij
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  )
}
