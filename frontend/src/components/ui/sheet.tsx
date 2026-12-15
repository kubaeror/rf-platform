import * as React from "react"
import { cva, type VariantProps } from "class-variance-authority"
import { Dialog as SheetPrimitive } from "radix-ui"
import { XIcon } from "lucide-react"

import { Button } from "@/components/ui/button"
import { cn } from "@/lib/utils"

const sheetSizeVariants = cva("", {
  variants: {
    size: {
      sm: "sm:max-w-sm",
      md: "sm:max-w-md",
      lg: "sm:max-w-lg",
      xl: "sm:max-w-xl",
      full: "sm:max-w-none",
    },
  },
  defaultVariants: {
    size: "md",
  },
})

export type SheetContentSize = NonNullable<
  VariantProps<typeof sheetSizeVariants>["size"]
>

export type SheetSide = "left" | "right" | "bottom"

const SheetCloseButtonContext = React.createContext(true)

const sheetSideClasses: Record<SheetSide, string> = {
  right:
    "inset-y-0 right-0 h-dvh max-h-dvh border-l data-open:animate-in data-open:fade-in-0 data-open:slide-in-from-right-10 data-closed:animate-out data-closed:fade-out-0 data-closed:slide-out-to-right-10",
  left:
    "inset-y-0 left-0 h-dvh max-h-dvh border-r data-open:animate-in data-open:fade-in-0 data-open:slide-in-from-left-10 data-closed:animate-out data-closed:fade-out-0 data-closed:slide-out-to-left-10",
  bottom:
    "inset-x-0 bottom-0 h-auto max-h-[min(85dvh,calc(100dvh-2rem))] rounded-t-xl border-t data-open:animate-in data-open:fade-in-0 data-open:slide-in-from-bottom-10 data-closed:animate-out data-closed:fade-out-0 data-closed:slide-out-to-bottom-10",
}

function Sheet({ ...props }: React.ComponentProps<typeof SheetPrimitive.Root>) {
  return <SheetPrimitive.Root data-slot="sheet" {...props} />
}

function SheetTrigger({
  ...props
}: React.ComponentProps<typeof SheetPrimitive.Trigger>) {
  return <SheetPrimitive.Trigger data-slot="sheet-trigger" {...props} />
}

function SheetClose({
  ...props
}: React.ComponentProps<typeof SheetPrimitive.Close>) {
  return <SheetPrimitive.Close data-slot="sheet-close" {...props} />
}

function SheetPortal({
  ...props
}: React.ComponentProps<typeof SheetPrimitive.Portal>) {
  return <SheetPrimitive.Portal data-slot="sheet-portal" {...props} />
}

function SheetOverlay({
  className,
  ...props
}: React.ComponentProps<typeof SheetPrimitive.Overlay>) {
  return (
    <SheetPrimitive.Overlay
      data-slot="sheet-overlay"
      className={cn(
        "fixed inset-0 isolate z-50 bg-overlay duration-100 supports-backdrop-filter:backdrop-blur-xs data-open:animate-in data-open:fade-in-0 data-closed:animate-out data-closed:fade-out-0",
        className
      )}
      {...props}
    />
  )
}

function SheetContent({
  className,
  children,
  side = "right",
  size = "md",
  showCloseButton = true,
  onCloseAutoFocus,
  ...props
}: React.ComponentProps<typeof SheetPrimitive.Content> & {
  side?: SheetSide
  size?: SheetContentSize
  showCloseButton?: boolean
}) {
  const isBottom = side === "bottom"
  // Controlled sheets (layer manager, analysis panel, mobile "More") have no
  // SheetTrigger ref, so remember the previously focused element on mount and
  // restore it when Radix closes the sheet.
  const returnFocusRef = React.useRef<HTMLElement | null>(null)
  const captureReturnFocus = React.useCallback((node: HTMLDivElement | null) => {
    if (!node || typeof document === "undefined") return
    const active = document.activeElement
    returnFocusRef.current =
      active instanceof HTMLElement && active !== document.body ? active : null
  }, [])
  const handleCloseAutoFocus = React.useCallback(
    (event: Event) => {
      onCloseAutoFocus?.(event)
      if (event.defaultPrevented) return
      const target = returnFocusRef.current
      if (target && target.isConnected) {
        event.preventDefault()
        target.focus({ preventScroll: true })
      }
    },
    [onCloseAutoFocus]
  )

  return (
    <SheetPortal>
      <SheetOverlay />
      <SheetPrimitive.Content
        ref={captureReturnFocus}
        data-slot="sheet-content"
        data-side={side}
        data-size={size}
        className={cn(
          "fixed z-50 flex w-full flex-col bg-popover bg-clip-padding text-sm text-popover-foreground shadow-lg transition duration-200 ease-in-out",
          sheetSideClasses[side],
          !isBottom && sheetSizeVariants({ size }),
          className
        )}
        {...props}
        onCloseAutoFocus={handleCloseAutoFocus}
      >
        <SheetCloseButtonContext.Provider value={showCloseButton}>
          <div
            data-slot="sheet-body"
            className={cn(
              "flex min-h-0 flex-col gap-4 overflow-y-auto",
              !isBottom && "flex-1"
            )}
          >
            {children}
          </div>
          {showCloseButton && (
            <SheetPrimitive.Close data-slot="sheet-close" asChild>
              <Button
                type="button"
                variant="ghost"
                size="icon-sm"
                className="absolute top-3 right-3 z-20"
              >
                <XIcon aria-hidden="true" />
                <span className="sr-only">Zamknij</span>
              </Button>
            </SheetPrimitive.Close>
          )}
        </SheetCloseButtonContext.Provider>
      </SheetPrimitive.Content>
    </SheetPortal>
  )
}

function SheetHeader({ className, ...props }: React.ComponentProps<"div">) {
  const showCloseButton = React.useContext(SheetCloseButtonContext)

  return (
    <div
      data-slot="sheet-header"
      className={cn(
        "sticky top-0 z-10 flex shrink-0 flex-col gap-0.5 border-b border-border bg-popover pt-4 pb-4 pl-4",
        showCloseButton ? "pr-12" : "pr-4",
        className
      )}
      {...props}
    />
  )
}

function SheetFooter({ className, ...props }: React.ComponentProps<"div">) {
  return (
    <div
      data-slot="sheet-footer"
      className={cn(
        "sticky bottom-0 z-10 mt-auto flex shrink-0 flex-col gap-2 border-t border-border bg-popover p-4",
        className
      )}
      {...props}
    />
  )
}

function SheetTitle({
  className,
  ...props
}: React.ComponentProps<typeof SheetPrimitive.Title>) {
  return (
    <SheetPrimitive.Title
      data-slot="sheet-title"
      className={cn(
        "font-heading text-base font-medium text-foreground",
        className
      )}
      {...props}
    />
  )
}

function SheetDescription({
  className,
  ...props
}: React.ComponentProps<typeof SheetPrimitive.Description>) {
  return (
    <SheetPrimitive.Description
      data-slot="sheet-description"
      className={cn("text-sm text-muted-foreground", className)}
      {...props}
    />
  )
}

export {
  Sheet,
  SheetTrigger,
  SheetClose,
  SheetContent,
  SheetHeader,
  SheetFooter,
  SheetTitle,
  SheetDescription,
  SheetPortal,
  SheetOverlay,
}
