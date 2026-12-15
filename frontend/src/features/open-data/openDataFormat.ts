import { EMPTY_VALUE } from '@/lib/format'
import { isKnownLabel, labelOf } from '@/lib/labels'
import type { NumberingPlan } from '@/types/api'

const PREFERRED_VALUE_KEYS = [
  'label',
  'name',
  'nazwa',
  'value',
  'wartosc',
  'description',
  'opis',
  'text',
] as const

const LEGAL_FORM_PREFERRED_KEYS = [
  'forma_prawna',
  'legal_form',
  ...PREFERRED_VALUE_KEYS,
] as const

const FIELD_KEY_LABELS: Record<string, string> = {
  legal_form: 'Forma prawna',
  forma_prawna: 'Forma prawna',
  code: 'Kod',
  kod: 'Kod',
  name: 'Nazwa',
  nazwa: 'Nazwa',
  label: 'Nazwa',
  value: 'Wartość',
  wartosc: 'Wartość',
  description: 'Opis',
  opis: 'Opis',
  type: 'Typ',
  typ: 'Typ',
  service: 'Usługa',
  usluga: 'Usługa',
  network: 'Sieć',
  siec: 'Sieć',
  active: 'Aktywna',
  aktywna: 'Aktywna',
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value)
}

function looksLikeJsonContainer(value: string): boolean {
  const trimmed = value.trim()

  return trimmed.startsWith('{') || trimmed.startsWith('[')
}

function parseJsonContainer(value: string): unknown | undefined {
  if (!looksLikeJsonContainer(value)) {
    return undefined
  }

  try {
    return JSON.parse(value.trim()) as unknown
  } catch {
    return undefined
  }
}

function stripJsonPunctuation(value: string): string {
  return value
    .replace(/[{}[\]]/g, ' ')
    .replace(/"/g, ' ')
    .replace(/\s+/g, ' ')
    .trim()
}

function isMeaningful(value: unknown): boolean {
  if (value === null || value === undefined) {
    return false
  }

  if (typeof value === 'string') {
    return value.trim().length > 0
  }

  if (Array.isArray(value)) {
    return value.some(isMeaningful)
  }

  if (isRecord(value)) {
    return Object.values(value).some(isMeaningful)
  }

  return true
}

function keyLabel(key: string): string {
  if (Object.prototype.hasOwnProperty.call(FIELD_KEY_LABELS, key)) {
    return FIELD_KEY_LABELS[key] as string
  }

  return key
    .replace(/[_-]+/g, ' ')
    .replace(/([a-ząćęłńóśźż])([A-ZĄĆĘŁŃÓŚŹŻ])/g, '$1 $2')
    .trim()
}

function summarizeGeneric(value: unknown, depth: number): string {
  if (value === null || value === undefined) {
    return ''
  }

  if (typeof value === 'string') {
    const trimmed = value.trim()
    if (!trimmed) {
      return ''
    }

    if (depth < 3) {
      const parsed = parseJsonContainer(trimmed)
      if (parsed !== undefined) {
        return summarizeGeneric(parsed, depth + 1)
      }
    }

    return looksLikeJsonContainer(trimmed)
      ? stripJsonPunctuation(trimmed)
      : trimmed
  }

  if (typeof value === 'number' || typeof value === 'boolean') {
    return String(value)
  }

  if (Array.isArray(value)) {
    return value
      .map((entry) => summarizeGeneric(entry, depth + 1))
      .filter((entry) => entry.length > 0)
      .join(', ')
  }

  if (!isRecord(value)) {
    return ''
  }

  for (const key of PREFERRED_VALUE_KEYS) {
    if (
      Object.prototype.hasOwnProperty.call(value, key) &&
      !isRecord(value[key]) &&
      !Array.isArray(value[key])
    ) {
      const rendered = summarizeGeneric(value[key], depth + 1)
      if (rendered) {
        return rendered
      }
    }
  }

  const entries = Object.entries(value).filter(([, entry]) =>
    isMeaningful(entry),
  )
  if (entries.length === 0) {
    return ''
  }

  return entries
    .map(([key, entry]) => {
      if (typeof entry === 'boolean') {
        return entry ? keyLabel(key) : ''
      }

      const rendered = summarizeGeneric(entry, depth + 1)
      if (!rendered) {
        return ''
      }

      return `${keyLabel(key)}: ${rendered}`
    })
    .filter((entry) => entry.length > 0)
    .join(', ')
}

function summarizeLegalForm(value: unknown, depth: number): string {
  if (value === null || value === undefined) {
    return ''
  }

  if (typeof value === 'string') {
    const trimmed = value.trim()
    if (!trimmed) {
      return ''
    }

    if (depth < 3) {
      const parsed = parseJsonContainer(trimmed)
      if (parsed !== undefined) {
        return summarizeLegalForm(parsed, depth + 1)
      }
    }

    return looksLikeJsonContainer(trimmed)
      ? stripJsonPunctuation(trimmed)
      : trimmed
  }

  if (typeof value === 'number' || typeof value === 'boolean') {
    return String(value)
  }

  if (Array.isArray(value)) {
    return value
      .map((entry) => summarizeLegalForm(entry, depth + 1))
      .filter((entry) => entry.length > 0)
      .join(', ')
  }

  if (!isRecord(value)) {
    return ''
  }

  for (const key of LEGAL_FORM_PREFERRED_KEYS) {
    if (Object.prototype.hasOwnProperty.call(value, key)) {
      const rendered = summarizeLegalForm(value[key], depth + 1)
      if (rendered) {
        return rendered
      }
    }
  }

  const entries = Object.entries(value).filter(([, entry]) =>
    isMeaningful(entry),
  )
  if (entries.length === 0) {
    return ''
  }

  if (
    entries.length === 1 &&
    typeof entries[0]?.[1] !== 'object' &&
    typeof entries[0]?.[1] !== 'boolean'
  ) {
    return summarizeLegalForm(entries[0]?.[1], depth + 1)
  }

  return entries
    .map(([key, entry]) => {
      if (typeof entry === 'boolean') {
        return entry ? keyLabel(key) : ''
      }

      const rendered = summarizeLegalForm(entry, depth + 1)
      if (!rendered) {
        return ''
      }

      return `${keyLabel(key)}: ${rendered}`
    })
    .filter((entry) => entry.length > 0)
    .join(', ')
}

/** Summarize opaque operator services/networks without exposing raw JSON. */
export function formatJsonSummary(value: unknown): string {
  const summary = summarizeGeneric(value, 0)

  return summary || EMPTY_VALUE
}

/** Render a raw legal form (plain text or JSON) as readable Polish text. */
export function formatLegalForm(value: unknown): string {
  const summary = summarizeLegalForm(value, 0)

  return summary || EMPTY_VALUE
}

/** Readable Polish zone label, preferring the source zone name. */
export function formatNumberingZone(
  plan: Pick<NumberingPlan, 'zone_ab' | 'zone_name' | 'zone_symbol'>,
): string {
  const name = plan.zone_name?.trim()
  if (name) {
    return name
  }

  const ab = plan.zone_ab?.trim()
  if (ab) {
    if (isKnownLabel('numberingZone', ab)) {
      return labelOf('numberingZone', ab)
    }

    return `Strefa ${ab}`
  }

  const symbol = plan.zone_symbol?.trim()
  if (!symbol) {
    return EMPTY_VALUE
  }

  const numericSymbol = /^Z(\d+)$/i.exec(symbol)?.[1]
  if (numericSymbol) {
    if (isKnownLabel('numberingZone', numericSymbol)) {
      return labelOf('numberingZone', numericSymbol)
    }

    return `Strefa ${numericSymbol}`
  }

  return `Strefa ${symbol}`
}

/** Readable Polish service description, falling back to a translated code. */
export function formatNumberingService(
  plan: Pick<
    NumberingPlan,
    'service_code' | 'service_description' | 'service_entity'
  >,
): string {
  const description = plan.service_description?.trim()
  if (description) {
    return description
  }

  const entity = plan.service_entity?.trim()
  if (entity) {
    return entity
  }

  return labelOf('numberingService', plan.service_code)
}
