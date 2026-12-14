import * as React from "react"

import { cn } from "@/lib/utils"

export interface SegmentedControlOption<T extends string> {
  value: T
  label: React.ReactNode
  disabled?: boolean
}

export interface SegmentedControlProps<T extends string> {
  value: T
  onValueChange: (value: T) => void
  options: readonly SegmentedControlOption<T>[]
  ariaLabel: string
  className?: string
}

function SegmentedControl<T extends string>({
  value,
  onValueChange,
  options,
  ariaLabel,
  className,
}: SegmentedControlProps<T>) {
  const buttonRefs = React.useRef<Array<HTMLButtonElement | null>>([])

  const selectedIndex = options.findIndex((option) => option.value === value)
  const firstEnabledIndex = options.findIndex((option) => !option.disabled)
  const tabbableIndex =
    selectedIndex >= 0 && !options[selectedIndex]?.disabled
      ? selectedIndex
      : firstEnabledIndex

  function findEnabledIndex(startIndex: number, step: 1 | -1): number {
    const count = options.length
    if (count === 0) {
      return -1
    }

    let index = startIndex
    for (let attempt = 0; attempt < count; attempt += 1) {
      index = (index + step + count) % count
      if (!options[index]?.disabled) {
        return index
      }
    }

    return -1
  }

  function handleKeyDown(event: React.KeyboardEvent<HTMLButtonElement>, index: number) {
    let nextIndex: number
    switch (event.key) {
      case "ArrowRight":
      case "ArrowDown":
        nextIndex = findEnabledIndex(index, 1)
        break
      case "ArrowLeft":
      case "ArrowUp":
        nextIndex = findEnabledIndex(index, -1)
        break
      case "Home":
        nextIndex = findEnabledIndex(-1, 1)
        break
      case "End":
        nextIndex = findEnabledIndex(options.length, -1)
        break
      default:
        return
    }

    event.preventDefault()
    if (nextIndex < 0) {
      return
    }

    const nextOption = options[nextIndex]
    if (!nextOption) {
      return
    }

    onValueChange(nextOption.value)
    buttonRefs.current[nextIndex]?.focus()
  }

  return (
    <div
      role="radiogroup"
      aria-label={ariaLabel}
      data-slot="segmented-control"
      className={cn(
        "inline-flex max-w-full flex-wrap items-center gap-1 rounded-lg bg-muted p-1 text-muted-foreground",
        className
      )}
    >
      {options.map((option, index) => {
        const checked = option.value === value
        return (
          <button
            key={option.value}
            ref={(element) => {
              buttonRefs.current[index] = element
            }}
            type="button"
            role="radio"
            aria-checked={checked}
            disabled={option.disabled}
            tabIndex={index === tabbableIndex ? 0 : -1}
            data-slot="segmented-control-item"
            data-state={checked ? "on" : "off"}
            onClick={() => onValueChange(option.value)}
            onKeyDown={(event) => handleKeyDown(event, index)}
            className={cn(
              "pointer-coarse:min-h-11 pointer-coarse:min-w-11 inline-flex min-h-8 shrink-0 items-center justify-center rounded-md border border-transparent px-3 py-1.5 text-sm font-medium whitespace-nowrap transition-colors outline-none select-none focus-visible:border-ring focus-visible:ring-3 focus-visible:ring-ring/50 disabled:pointer-events-none disabled:opacity-50 data-[state=on]:bg-background data-[state=on]:text-foreground data-[state=on]:shadow-sm data-[state=off]:text-muted-foreground data-[state=off]:hover:text-foreground"
            )}
          >
            {option.label}
          </button>
        )
      })}
    </div>
  )
}

export { SegmentedControl }
