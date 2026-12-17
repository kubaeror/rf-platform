import {
  addDays,
  addMonths,
  differenceInCalendarDays,
  format,
  isAfter,
  isBefore,
  isValid,
  parseISO,
  startOfDay,
} from 'date-fns'

/** Earliest day exposed by the time-travel control. */
export const MIN_AS_OF = '2026-01-01'

const AS_OF_FORMAT = 'yyyy-MM-dd'
const LABEL_FORMAT = 'dd.MM.yyyy'

export function today(): Date {
  return startOfDay(new Date())
}

export function minAsOfDate(): Date {
  return parseISO(MIN_AS_OF)
}

/** Keep a date inside the supported `MIN_AS_OF`..today range. */
export function clampAsOfDate(date: Date): Date {
  const day = startOfDay(date)
  const min = minAsOfDate()
  const max = today()

  if (isBefore(day, min)) {
    return min
  }

  if (isAfter(day, max)) {
    return max
  }

  return day
}

/** Format a date as the `YYYY-MM-DD` value used by the API and URL. */
export function dateToAsOf(date: Date): string {
  return format(clampAsOfDate(date), AS_OF_FORMAT)
}

/** Parse an `as_of` value, defaulting to today and clamping the range. */
export function asOfToDate(asOf: string | null): Date {
  if (!asOf) {
    return today()
  }

  const parsed = parseISO(asOf)

  if (!isValid(parsed)) {
    return today()
  }

  return clampAsOfDate(parsed)
}

/** Canonicalize an `as_of` value, returning null for invalid input. */
export function normalizeAsOf(asOf: string | null): string | null {
  if (!asOf) {
    return null
  }

  const parsed = parseISO(asOf)

  if (!isValid(parsed)) {
    return null
  }

  return dateToAsOf(parsed)
}

/** Day offset used by the range slider, where 0 is `MIN_AS_OF`. */
export function asOfToOffset(asOf: string | null): number {
  return differenceInCalendarDays(asOfToDate(asOf), minAsOfDate())
}

/** Convert a slider day offset back into an `as_of` value. */
export function offsetToAsOf(offset: number): string {
  return dateToAsOf(addDays(minAsOfDate(), offset))
}

/** Largest slider offset, i.e. today. */
export function maxAsOfOffset(): number {
  return differenceInCalendarDays(today(), minAsOfDate())
}

/** Human-readable chip/badge text; `null` means follow the current data. */
export function formatAsOfLabel(asOf: string | null): string {
  return asOf ? format(asOfToDate(asOf), LABEL_FORMAT) : 'Teraz'
}

/** Advance an `as_of` value by whole months, clamped to today. */
export function addMonthsAsOf(asOf: string | null, amount: number): string {
  return dateToAsOf(addMonths(asOfToDate(asOf), amount))
}

/** Move an `as_of` value by whole days, clamped to the supported range. */
export function addDaysAsOf(asOf: string | null, amount: number): string {
  return dateToAsOf(addDays(asOfToDate(asOf), amount))
}
