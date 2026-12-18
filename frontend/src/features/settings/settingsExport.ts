import { mapQueryValidationError } from '@/features/map/mapSearch'
import type {
  DistanceUnit,
  FrequencyUnit,
  UserPreferences,
} from '@/types/api'

export const SETTINGS_EXPORT_VERSION = 1

export type SettingsExportPreferences = Pick<
  UserPreferences,
  | 'toast_enabled'
  | 'sound_enabled'
  | 'default_map_query'
  | 'frequency_unit'
  | 'distance_unit'
>

export interface SettingsExportPayload {
  version: typeof SETTINGS_EXPORT_VERSION
  preferences: SettingsExportPreferences
}

export type SettingsImportResult =
  | { ok: true; preferences: SettingsExportPreferences }
  | { ok: false; error: string }

const IMPORT_ERROR_PREFIX = 'Nieprawidłowy plik ustawień'

const TOP_LEVEL_KEYS = ['version', 'preferences'] as const
const PREFERENCE_KEYS = [
  'toast_enabled',
  'sound_enabled',
  'default_map_query',
  'frequency_unit',
  'distance_unit',
] as const

function isPlainObject(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value)
}

function hasExactKeys(
  value: Record<string, unknown>,
  expected: readonly string[],
): boolean {
  const keys = Object.keys(value)
  return (
    keys.length === expected.length &&
    expected.every((key) => Object.prototype.hasOwnProperty.call(value, key))
  )
}

function isFrequencyUnit(value: unknown): value is FrequencyUnit {
  return value === 'auto' || value === 'mhz' || value === 'ghz'
}

function isDistanceUnit(value: unknown): value is DistanceUnit {
  return value === 'km' || value === 'mi'
}

function invalid(reason: string): SettingsImportResult {
  return { ok: false, error: `${IMPORT_ERROR_PREFIX}: ${reason}` }
}

/** Build the versioned export payload with only the five preference fields. */
export function buildSettingsExport(
  preferences: SettingsExportPreferences,
): SettingsExportPayload {
  return {
    version: SETTINGS_EXPORT_VERSION,
    preferences: {
      toast_enabled: preferences.toast_enabled,
      sound_enabled: preferences.sound_enabled,
      default_map_query: preferences.default_map_query,
      frequency_unit: preferences.frequency_unit,
      distance_unit: preferences.distance_unit,
    },
  }
}

/** Serialize preferences as pretty-printed JSON for download. */
export function serializeSettingsExport(
  preferences: SettingsExportPreferences,
): string {
  return JSON.stringify(buildSettingsExport(preferences), null, 2)
}

/** Local-date filename `rf-settings-YYYYMMDD.json`. */
export function settingsExportFilename(date: Date = new Date()): string {
  const year = String(date.getFullYear())
  const month = String(date.getMonth() + 1).padStart(2, '0')
  const day = String(date.getDate()).padStart(2, '0')
  return `rf-settings-${year}${month}${day}.json`
}

/**
 * Strictly validate an exported settings file. Only version 1 with exactly the
 * five known preference fields (correct types, enums, and allowlisted map
 * query) is accepted; account identifiers, secrets, and extra fields are
 * rejected without echoing caller-controlled keys or values.
 */
export function parseSettingsExport(raw: string): SettingsImportResult {
  let parsed: unknown
  try {
    parsed = JSON.parse(raw)
  } catch {
    return invalid('plik nie jest poprawnym JSON-em.')
  }

  if (!isPlainObject(parsed)) {
    return invalid('oczekiwano obiektu JSON.')
  }

  if (!hasExactKeys(parsed, TOP_LEVEL_KEYS)) {
    return invalid('nieprawidłowy zestaw pól pliku.')
  }

  if (parsed.version !== SETTINGS_EXPORT_VERSION) {
    return invalid('nieobsługiwana wersja pliku (oczekiwano wersji 1).')
  }

  const preferences = parsed.preferences
  if (!isPlainObject(preferences)) {
    return invalid('pole „preferences” musi być obiektem.')
  }

  if (!hasExactKeys(preferences, PREFERENCE_KEYS)) {
    return invalid('nieprawidłowy zestaw pól preferencji.')
  }

  const toastEnabled = preferences.toast_enabled
  const soundEnabled = preferences.sound_enabled
  if (typeof toastEnabled !== 'boolean' || typeof soundEnabled !== 'boolean') {
    return invalid('pola powiadomień muszą być wartościami logicznymi.')
  }

  const defaultMapQuery = preferences.default_map_query
  if (defaultMapQuery !== null && typeof defaultMapQuery !== 'string') {
    return invalid('pole „default_map_query” musi być null albo tekstem.')
  }
  if (typeof defaultMapQuery === 'string') {
    if (defaultMapQuery.trim() === '') {
      return invalid(
        'pole „default_map_query” musi być null albo niepustym zapytaniem mapy.',
      )
    }
    if (mapQueryValidationError(defaultMapQuery) !== null) {
      return invalid(
        'pole „default_map_query” zawiera niedozwolone parametry mapy.',
      )
    }
  }

  const frequencyUnit = preferences.frequency_unit
  if (!isFrequencyUnit(frequencyUnit)) {
    return invalid('pole „frequency_unit” ma nieprawidłową wartość.')
  }

  const distanceUnit = preferences.distance_unit
  if (!isDistanceUnit(distanceUnit)) {
    return invalid('pole „distance_unit” ma nieprawidłową wartość.')
  }

  return {
    ok: true,
    preferences: {
      toast_enabled: toastEnabled,
      sound_enabled: soundEnabled,
      default_map_query: defaultMapQuery,
      frequency_unit: frequencyUnit,
      distance_unit: distanceUnit,
    },
  }
}
