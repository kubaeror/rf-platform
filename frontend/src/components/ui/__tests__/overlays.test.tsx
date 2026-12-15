import { render, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { useState } from 'react'
import { beforeAll, describe, expect, it, vi } from 'vitest'

import { Button } from '../button'
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
  DialogTrigger,
} from '../dialog'
import {
  AlertDialog,
  AlertDialogAction,
  AlertDialogCancel,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogTitle,
  AlertDialogTrigger,
} from '../alert-dialog'
import {
  Sheet,
  SheetContent,
  SheetDescription,
  SheetFooter,
  SheetHeader,
  SheetTitle,
  SheetTrigger,
} from '../sheet'

beforeAll(() => {
  // Radix overlays use pointer-capture and scroll APIs that jsdom lacks.
  Element.prototype.hasPointerCapture = () => false
  Element.prototype.setPointerCapture = () => {}
  Element.prototype.releasePointerCapture = () => {}
  Element.prototype.scrollIntoView = () => {}
})

function DialogExample() {
  const [clicks, setClicks] = useState(0)

  return (
    <Dialog>
      <DialogTrigger asChild>
        <Button>Otwórz dialog</Button>
      </DialogTrigger>
      <DialogContent>
        <DialogHeader>
          <DialogTitle>Testowy dialog</DialogTitle>
          <DialogDescription>Opis testowego dialogu.</DialogDescription>
        </DialogHeader>
        <Button onClick={() => setClicks((value) => value + 1)}>
          Licznik: {clicks}
        </Button>
        <DialogFooter>
          <Button>Zapisz</Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  )
}

describe('Dialog', () => {
  it('closes via the Polish close button and restores focus to the trigger', async () => {
    const user = userEvent.setup()

    render(<DialogExample />)

    const trigger = screen.getByRole('button', { name: 'Otwórz dialog' })
    await user.click(trigger)

    const dialog = await screen.findByRole('dialog', {
      name: 'Testowy dialog',
    })

    const close = within(dialog).getByRole('button', { name: 'Zamknij' })
    expect(close).toHaveClass(
      'pointer-coarse:min-h-11',
      'pointer-coarse:min-w-11',
    )

    await user.click(close)

    await waitFor(() => {
      expect(screen.queryByRole('dialog')).not.toBeInTheDocument()
    })
    await waitFor(() => expect(trigger).toHaveFocus())
  })

  it('closes on Escape and restores focus to the trigger', async () => {
    const user = userEvent.setup()

    render(<DialogExample />)

    const trigger = screen.getByRole('button', { name: 'Otwórz dialog' })
    await user.click(trigger)
    await screen.findByRole('dialog', { name: 'Testowy dialog' })

    await user.keyboard('{Escape}')

    await waitFor(() => {
      expect(screen.queryByRole('dialog')).not.toBeInTheDocument()
    })
    await waitFor(() => expect(trigger).toHaveFocus())
  })

  it('closes when the overlay is clicked', async () => {
    const user = userEvent.setup()

    render(<DialogExample />)
    await user.click(screen.getByRole('button', { name: 'Otwórz dialog' }))
    await screen.findByRole('dialog', { name: 'Testowy dialog' })

    const overlay = document.querySelector('[data-slot="dialog-overlay"]')
    expect(overlay).not.toBeNull()
    await user.click(overlay as Element)

    await waitFor(() => {
      expect(screen.queryByRole('dialog')).not.toBeInTheDocument()
    })
  })

  it('keeps interactions inside the dialog clickable', async () => {
    const user = userEvent.setup()

    render(<DialogExample />)
    await user.click(screen.getByRole('button', { name: 'Otwórz dialog' }))

    const dialog = await screen.findByRole('dialog', {
      name: 'Testowy dialog',
    })
    await user.click(
      within(dialog).getByRole('button', { name: 'Licznik: 0' }),
    )

    expect(
      within(dialog).getByRole('button', { name: 'Licznik: 1' }),
    ).toBeInTheDocument()
  })

  it('exposes a sticky header/footer and a scrollable body constrained to the viewport', async () => {
    const user = userEvent.setup()

    render(<DialogExample />)
    await user.click(screen.getByRole('button', { name: 'Otwórz dialog' }))
    const dialog = await screen.findByRole('dialog', {
      name: 'Testowy dialog',
    })

    expect(dialog).toHaveClass('max-h-[calc(100dvh-2rem)]')
    const body = dialog.querySelector('[data-slot="dialog-body"]')
    expect(body).toHaveClass('overflow-y-auto', 'min-h-0')
    expect(
      within(dialog)
        .getByText('Testowy dialog')
        .closest('[data-slot="dialog-header"]'),
    ).toHaveClass('sticky', 'top-0', 'bg-popover', 'pr-12')
    expect(
      within(dialog)
        .getByText('Zapisz')
        .closest('[data-slot="dialog-footer"]'),
    ).toHaveClass('sticky', 'bottom-0', 'bg-muted')
  })

  it('omits the close-button right padding from DialogHeader when showCloseButton is false', () => {
    render(
      <Dialog open>
        <DialogContent showCloseButton={false}>
          <DialogHeader>
            <DialogTitle>Bez zamknięcia</DialogTitle>
            <DialogDescription>Opis bez przycisku zamknięcia.</DialogDescription>
          </DialogHeader>
        </DialogContent>
      </Dialog>,
    )

    const dialog = screen.getByRole('dialog')
    const header = dialog.querySelector(
      '[data-slot="dialog-header"]',
    ) as HTMLElement
    expect(header).toHaveClass('pr-4')
    expect(header).not.toHaveClass('pr-12')
    expect(
      within(dialog).queryByRole('button', { name: 'Zamknij' }),
    ).not.toBeInTheDocument()
  })

  it('merges caller classNames on DialogContent, Header, Footer, Title and Description', () => {
    render(
      <Dialog open>
        <DialogContent className="custom-dialog-content">
          <DialogHeader className="custom-dialog-header">
            <DialogTitle className="custom-dialog-title">Tytuł</DialogTitle>
            <DialogDescription className="custom-dialog-description">
              Opis
            </DialogDescription>
          </DialogHeader>
          <DialogFooter className="custom-dialog-footer">
            <Button>Zapisz</Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>,
    )

    const dialog = screen.getByRole('dialog')
    expect(dialog).toHaveClass('custom-dialog-content', 'fixed', 'z-50')
    expect(
      dialog.querySelector('[data-slot="dialog-header"]'),
    ).toHaveClass('custom-dialog-header', 'sticky', 'pr-12')
    expect(
      dialog.querySelector('[data-slot="dialog-footer"]'),
    ).toHaveClass('custom-dialog-footer', 'sticky')
    expect(dialog.querySelector('[data-slot="dialog-title"]')).toHaveClass(
      'custom-dialog-title',
      'font-heading',
    )
    expect(
      dialog.querySelector('[data-slot="dialog-description"]'),
    ).toHaveClass('custom-dialog-description', 'text-muted-foreground')
  })

  it.each([
    ['sm', 'sm:max-w-sm'],
    ['md', 'sm:max-w-md'],
    ['lg', 'sm:max-w-lg'],
    ['xl', 'sm:max-w-xl'],
    ['full', 'sm:max-w-[calc(100vw-2rem)]'],
  ] as const)(
    'maps DialogContent size=%s to its width variant',
    (size, widthClass) => {
      render(
        <Dialog open>
          <DialogContent size={size}>
            <DialogHeader>
              <DialogTitle>Rozmiar</DialogTitle>
              <DialogDescription>Opis rozmiaru.</DialogDescription>
            </DialogHeader>
          </DialogContent>
        </Dialog>,
      )

      const dialog = screen.getByRole('dialog')
      expect(dialog).toHaveAttribute('data-size', size)
      expect(dialog).toHaveClass(widthClass)
      expect(dialog).toHaveClass('max-h-[calc(100dvh-2rem)]')
    },
  )

  it('renders a Polish Zamknij button for DialogFooter showCloseButton', async () => {
    const user = userEvent.setup()
    const onOpenChange = vi.fn()

    render(
      <Dialog open onOpenChange={onOpenChange}>
        <DialogContent showCloseButton={false}>
          <DialogHeader>
            <DialogTitle>Stopka</DialogTitle>
            <DialogDescription>Opis stopki.</DialogDescription>
          </DialogHeader>
          <DialogFooter showCloseButton />
        </DialogContent>
      </Dialog>,
    )

    const close = screen.getByRole('button', { name: 'Zamknij' })
    expect(close).toHaveTextContent('Zamknij')

    await user.click(close)
    expect(onOpenChange).toHaveBeenCalledWith(false)
  })
})

function SheetExample() {
  return (
    <Sheet>
      <SheetTrigger asChild>
        <Button>Otwórz panel</Button>
      </SheetTrigger>
      <SheetContent>
        <SheetHeader>
          <SheetTitle>Testowy panel</SheetTitle>
          <SheetDescription>Opis testowego panelu.</SheetDescription>
        </SheetHeader>
        <p>Treść panelu</p>
        <SheetFooter>
          <Button>Zapisz</Button>
        </SheetFooter>
      </SheetContent>
    </Sheet>
  )
}

describe('Sheet', () => {
  it('closes via the Polish close button and restores focus to the trigger', async () => {
    const user = userEvent.setup()

    render(<SheetExample />)

    const trigger = screen.getByRole('button', { name: 'Otwórz panel' })
    await user.click(trigger)

    const sheet = await screen.findByRole('dialog', { name: 'Testowy panel' })

    const close = within(sheet).getByRole('button', { name: 'Zamknij' })
    expect(close).toHaveClass(
      'pointer-coarse:min-h-11',
      'pointer-coarse:min-w-11',
    )

    await user.click(close)

    await waitFor(() => {
      expect(screen.queryByRole('dialog')).not.toBeInTheDocument()
    })
    await waitFor(() => expect(trigger).toHaveFocus())
  })

  it('closes on Escape and restores focus to the trigger', async () => {
    const user = userEvent.setup()

    render(<SheetExample />)

    const trigger = screen.getByRole('button', { name: 'Otwórz panel' })
    await user.click(trigger)
    await screen.findByRole('dialog', { name: 'Testowy panel' })

    await user.keyboard('{Escape}')

    await waitFor(() => {
      expect(screen.queryByRole('dialog')).not.toBeInTheDocument()
    })
    await waitFor(() => expect(trigger).toHaveFocus())
  })

  it('keeps header/footer sticky inside the scrollable body', async () => {
    const user = userEvent.setup()

    render(<SheetExample />)
    await user.click(screen.getByRole('button', { name: 'Otwórz panel' }))
    const sheet = await screen.findByRole('dialog', { name: 'Testowy panel' })

    const body = sheet.querySelector('[data-slot="sheet-body"]')
    expect(body).toHaveClass('overflow-y-auto', 'min-h-0')
    expect(
      within(sheet)
        .getByText('Testowy panel')
        .closest('[data-slot="sheet-header"]'),
    ).toHaveClass('sticky', 'top-0', 'bg-popover', 'pr-12')
    expect(
      within(sheet)
        .getByText('Zapisz')
        .closest('[data-slot="sheet-footer"]'),
    ).toHaveClass('sticky', 'bottom-0', 'bg-popover')
  })

  it('omits the close-button right padding from SheetHeader when showCloseButton is false', () => {
    render(
      <Sheet open>
        <SheetContent showCloseButton={false}>
          <SheetHeader>
            <SheetTitle>Panel bez zamknięcia</SheetTitle>
            <SheetDescription>Opis bez przycisku.</SheetDescription>
          </SheetHeader>
        </SheetContent>
      </Sheet>,
    )

    const sheet = screen.getByRole('dialog')
    const header = sheet.querySelector(
      '[data-slot="sheet-header"]',
    ) as HTMLElement
    expect(header).toHaveClass('pr-4')
    expect(header).not.toHaveClass('pr-12')
    expect(
      within(sheet).queryByRole('button', { name: 'Zamknij' }),
    ).not.toBeInTheDocument()
  })

  it.each([
    ['sm', 'sm:max-w-sm'],
    ['md', 'sm:max-w-md'],
    ['lg', 'sm:max-w-lg'],
    ['xl', 'sm:max-w-xl'],
    ['full', 'sm:max-w-none'],
  ] as const)(
    'maps right SheetContent size=%s to its width variant without side width conflicts',
    (size, widthClass) => {
      render(
        <Sheet open>
          <SheetContent side="right" size={size}>
            <SheetTitle>Panel</SheetTitle>
            <SheetDescription>Opis panelu.</SheetDescription>
          </SheetContent>
        </Sheet>,
      )

      const sheet = screen.getByRole('dialog')
      expect(sheet).toHaveAttribute('data-side', 'right')
      expect(sheet).toHaveAttribute('data-size', size)
      expect(sheet).toHaveClass('w-full', widthClass)
      expect(sheet.className).not.toMatch(/data-\[side=(left|right)\]:w-/)
      expect(sheet).not.toHaveClass('w-3/4')
      expect(sheet).not.toHaveClass('max-w-md')
    },
  )

  it('uses full width on mobile for left sheets and lets callers override width cleanly', () => {
    const { rerender } = render(
      <Sheet open>
        <SheetContent side="left" size="lg">
          <SheetTitle>Panel</SheetTitle>
          <SheetDescription>Opis panelu.</SheetDescription>
        </SheetContent>
      </Sheet>,
    )

    let sheet = screen.getByRole('dialog')
    expect(sheet).toHaveAttribute('data-side', 'left')
    expect(sheet).toHaveClass('w-full', 'sm:max-w-lg')
    expect(sheet).not.toHaveClass('max-w-lg')
    expect(sheet.className).not.toMatch(/data-\[side=(left|right)\]:w-/)

    rerender(
      <Sheet open>
        <SheetContent
          side="right"
          size="md"
          className="w-full sm:max-w-5xl"
        >
          <SheetTitle>Panel</SheetTitle>
          <SheetDescription>Opis panelu.</SheetDescription>
        </SheetContent>
      </Sheet>,
    )

    sheet = screen.getByRole('dialog')
    expect(sheet).toHaveClass('w-full', 'sm:max-w-5xl')
    expect(sheet).not.toHaveClass('sm:max-w-md')
  })

  it('constrains bottom sheets in height and scrolls their body', () => {
    render(
      <Sheet open>
        <SheetContent side="bottom" size="lg">
          <SheetHeader>
            <SheetTitle>Dolny panel</SheetTitle>
            <SheetDescription>Opis dolnego panelu.</SheetDescription>
          </SheetHeader>
          <p>Treść dolnego panelu</p>
        </SheetContent>
      </Sheet>,
    )

    const sheet = screen.getByRole('dialog')
    expect(sheet).toHaveAttribute('data-side', 'bottom')
    expect(sheet).toHaveClass('inset-x-0', 'bottom-0')
    expect(sheet).toHaveClass('max-h-[min(85dvh,calc(100dvh-2rem))]')
    expect(sheet).not.toHaveClass('h-full')
    expect(sheet.querySelector('[data-slot="sheet-body"]')).toHaveClass(
      'overflow-y-auto',
      'min-h-0',
    )
  })
})

describe('AlertDialog', () => {
  it('confirms and cancels destructive actions', async () => {
    const user = userEvent.setup()
    const onConfirm = vi.fn()

    render(
      <AlertDialog>
        <AlertDialogTrigger asChild>
          <Button>Usuń element</Button>
        </AlertDialogTrigger>
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>Usunąć element?</AlertDialogTitle>
            <AlertDialogDescription>
              Tej operacji nie można cofnąć.
            </AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel>Anuluj</AlertDialogCancel>
            <AlertDialogAction onClick={onConfirm}>Usuń</AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>,
    )

    const trigger = screen.getByRole('button', { name: 'Usuń element' })
    await user.click(trigger)

    let alert = await screen.findByRole('alertdialog', {
      name: 'Usunąć element?',
    })
    expect(alert).toHaveAccessibleDescription('Tej operacji nie można cofnąć.')
    expect(
      within(alert).getByRole('button', { name: 'Anuluj' }),
    ).toHaveAttribute('data-variant', 'outline')
    expect(
      within(alert).getByRole('button', { name: 'Usuń' }),
    ).toHaveAttribute('data-variant', 'destructive')

    await user.click(within(alert).getByRole('button', { name: 'Anuluj' }))
    await waitFor(() => {
      expect(screen.queryByRole('alertdialog')).not.toBeInTheDocument()
    })
    await waitFor(() => expect(trigger).toHaveFocus())
    expect(onConfirm).not.toHaveBeenCalled()

    await user.click(trigger)
    alert = await screen.findByRole('alertdialog', {
      name: 'Usunąć element?',
    })
    await user.click(within(alert).getByRole('button', { name: 'Usuń' }))
    await waitFor(() => {
      expect(screen.queryByRole('alertdialog')).not.toBeInTheDocument()
    })
    expect(onConfirm).toHaveBeenCalledTimes(1)
  })

  it('supports explicit size variants and viewport constraints', () => {
    render(
      <AlertDialog open>
        <AlertDialogContent size="lg">
          <AlertDialogHeader>
            <AlertDialogTitle>Potwierdzenie</AlertDialogTitle>
            <AlertDialogDescription>Opis potwierdzenia.</AlertDialogDescription>
          </AlertDialogHeader>
        </AlertDialogContent>
      </AlertDialog>,
    )

    const alert = screen.getByRole('alertdialog')
    expect(alert).toHaveAttribute('data-size', 'lg')
    expect(alert).toHaveClass('max-h-[calc(100dvh-2rem)]', 'sm:max-w-lg')
    expect(alert.querySelector('[data-slot="alert-dialog-body"]')).toHaveClass(
      'overflow-y-auto',
      'min-h-0',
    )
  })
})
