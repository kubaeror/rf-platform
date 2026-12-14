import { useEffect, useState } from 'react'

/**
 * Debounce a changing value. Inputs must stay controlled by the caller so the
 * visible value updates immediately; only derived queries/URL writes wait.
 */
export function useDebouncedValue<T>(value: T, delayMs = 250): T {
  const [debounced, setDebounced] = useState(value)

  useEffect(() => {
    if (Object.is(value, debounced)) {
      return
    }

    const timer = setTimeout(
      () => setDebounced(value),
      Math.max(0, delayMs),
    )

    return () => {
      clearTimeout(timer)
    }
  }, [debounced, delayMs, value])

  return debounced
}
