import { describe, expect, it } from 'vitest'

import {
  UNKNOWN_WATCHDOG_LABEL,
  alertEventStatusLabel,
  watchdogChannelLabel,
  watchdogEventLabel,
} from './watchdogLabels'

describe('watchdog label lookups', () => {
  it('returns Polish labels for known codes and trims whitespace', () => {
    expect(watchdogEventLabel(' STATION_NEW ')).toBe('Nowa stacja')
    expect(watchdogEventLabel('SATELLITE_PASS')).toBe('Przelot satelity')
    expect(watchdogChannelLabel('DISCORD_WEBHOOK')).toBe('Discord')
    expect(alertEventStatusLabel('SENT')).toBe('Wysłany')
  })

  it('returns the Polish fallback for blank input', () => {
    expect(watchdogEventLabel('')).toBe(UNKNOWN_WATCHDOG_LABEL)
    expect(watchdogChannelLabel('   ')).toBe(UNKNOWN_WATCHDOG_LABEL)
    expect(alertEventStatusLabel('')).toBe(UNKNOWN_WATCHDOG_LABEL)
  })

  it.each([
    'constructor',
    'toString',
    '__proto__',
    'hasOwnProperty',
    'valueOf',
  ])('does not resolve inherited Object.prototype key %s as a label', (key) => {
    expect(watchdogEventLabel(key)).toBe(UNKNOWN_WATCHDOG_LABEL)
    expect(watchdogChannelLabel(key)).toBe(UNKNOWN_WATCHDOG_LABEL)
    expect(alertEventStatusLabel(key)).toBe(UNKNOWN_WATCHDOG_LABEL)
  })
})
