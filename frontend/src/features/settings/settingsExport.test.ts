import { describe, expect, it } from 'vitest'

import type { UserPreferences } from '@/types/api'

import {
  SETTINGS_EXPORT_VERSION,
  buildSettingsExport,
  parseSettingsExport,
  serializeSettingsExport,
  settingsExportFilename,
  type SettingsExportPreferences,
} from './settingsExport'

const PREFERENCES: UserPreferences = {
  toast_enabled: false,
  sound_enabled: true,
  default_map_query: 'as_of=2026-09-30&layers=stations&lat=52.2&lon=21&z=10',
  frequency_unit: 'ghz',
  distance_unit: 'mi',
  updated_at: '2026-12-14T12:00:00Z',
}

const EXPORTED_PREFERENCES: SettingsExportPreferences = {
  toast_enabled: false,
  sound_enabled: true,
  default_map_query: 'as_of=2026-09-30&layers=stations&lat=52.2&lon=21&z=10',
  frequency_unit: 'ghz',
  distance_unit: 'mi',
}

function payload(overrides: Record<string, unknown> = {}) {
  return {
    version: SETTINGS_EXPORT_VERSION,
    preferences: { ...EXPORTED_PREFERENCES, ...overrides },
  }
}

describe('settings export', () => {
  it('builds a versioned payload with only the five preference fields', () => {
    const exported = buildSettingsExport(PREFERENCES)

    expect(exported).toEqual({
      version: 1,
      preferences: EXPORTED_PREFERENCES,
    })
    expect(exported.preferences).not.toHaveProperty('updated_at')
    expect(Object.keys(exported.preferences).sort()).toEqual([
      'default_map_query',
      'distance_unit',
      'frequency_unit',
      'sound_enabled',
      'toast_enabled',
    ])
  })

  it('serializes and parses back losslessly (round-trip)', () => {
    const text = serializeSettingsExport(PREFERENCES)

    expect(JSON.parse(text)).toEqual({
      version: 1,
      preferences: EXPORTED_PREFERENCES,
    })

    const parsed = parseSettingsExport(text)
    expect(parsed).toEqual({
      ok: true,
      preferences: EXPORTED_PREFERENCES,
    })
  })

  it('formats the download filename with a local YYYYMMDD date', () => {
    expect(settingsExportFilename(new Date(2026, 0, 5, 12, 0, 32))).toBe(
      'rf-settings-20260105.json',
    )
    expect(settingsExportFilename(new Date(2026, 11, 14, 23, 59, 59))).toBe(
      'rf-settings-20261214.json',
    )
  })

  it('accepts null and every allowlisted map query parameter', () => {
    for (const query of [
      null,
      'as_of=2026-09-30&panel=stations&panel_closed=1&station=s1&live=repeater%3Ar1&bts=uke%3A1&lat=52.2&lon=21&z=10&layers=stations,links',
    ]) {
      const result = parseSettingsExport(
        JSON.stringify(payload({ default_map_query: query })),
      )
      expect(result, String(query)).toMatchObject({
        ok: true,
        preferences: { default_map_query: query },
      })
    }
  })

  it('rejects malformed JSON and invalid top-level shapes', () => {
    for (const raw of [
      '{',
      '',
      'null',
      '[]',
      '"text"',
      JSON.stringify({ version: 1 }),
      JSON.stringify({ preferences: EXPORTED_PREFERENCES }),
      JSON.stringify({
        version: 1,
        preferences: EXPORTED_PREFERENCES,
        user_id: '00000000-0000-0000-0000-000000000001',
      }),
      JSON.stringify({ ...payload(), secret: 'token' }),
    ]) {
      const result = parseSettingsExport(raw)
      expect(result.ok, raw).toBe(false)
      if (!result.ok) {
        expect(result.error).toContain('Nieprawidłowy plik ustawień')
        expect(result.error).not.toContain('token')
      }
    }
  })

  it('rejects unsupported versions and non-numeric versions', () => {
    for (const version of [2, 0, '1', null, undefined]) {
      const result = parseSettingsExport(
        JSON.stringify({ ...payload(), version }),
      )
      expect(result.ok, String(version)).toBe(false)
    }
  })

  it('rejects missing, extra and non-object preferences fields', () => {
    const missing = { ...EXPORTED_PREFERENCES } as Record<string, unknown>
    delete missing.sound_enabled
    for (const raw of [
      JSON.stringify({ version: 1, preferences: missing }),
      JSON.stringify(payload({ updated_at: '2026-12-14T12:00:00Z' })),
      JSON.stringify(payload({ user_id: 'user-1' })),
      JSON.stringify(payload({ secret: 'do-not-import' })),
      JSON.stringify({ version: 1, preferences: null }),
      JSON.stringify({ version: 1, preferences: [] }),
      JSON.stringify({ version: 1, preferences: 'text' }),
    ]) {
      const result = parseSettingsExport(raw)
      expect(result.ok, raw).toBe(false)
      if (!result.ok) {
        expect(result.error).toContain('Nieprawidłowy plik ustawień')
        expect(result.error).not.toContain('do-not-import')
      }
    }
  })

  it('rejects wrong types, enums and invalid default map queries', () => {
    for (const overrides of [
      { toast_enabled: 'true' },
      { sound_enabled: 1 },
      { default_map_query: 42 },
      { default_map_query: true },
      { default_map_query: '' },
      { default_map_query: '   ' },
      { default_map_query: '?lat=1' },
      { default_map_query: 'unknown=1' },
      { default_map_query: 'lat=1&lat=2' },
      { default_map_query: '=1' },
      { default_map_query: `lat=${'1'.repeat(1997)}` },
      { frequency_unit: 'hz' },
      { frequency_unit: 'AUTO' },
      { distance_unit: 'm' },
      { distance_unit: 'KM' },
    ]) {
      const result = parseSettingsExport(
        JSON.stringify(payload(overrides)),
      )
      expect(result.ok, JSON.stringify(overrides)).toBe(false)
      if (!result.ok) {
        expect(result.error).toContain('Nieprawidłowy plik ustawień')
      }
    }
  })

  it('accepts a 2000-character map query and rejects 2001 characters', () => {
    const exact = `layers=${'ą'.repeat(1993)}`
    expect([...exact].length).toBe(2000)
    expect(
      parseSettingsExport(
        JSON.stringify(payload({ default_map_query: exact })),
      ).ok,
    ).toBe(true)

    const tooLong = `layers=${'ą'.repeat(1994)}`
    expect(
      parseSettingsExport(
        JSON.stringify(payload({ default_map_query: tooLong })),
      ).ok,
    ).toBe(false)
  })
})
