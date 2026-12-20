import { describe, expect, it } from 'vitest'

import {
  UNKNOWN_WATCHDOG_LABEL,
  alertEventStatusLabel,
  formatWatchdogBtsTargetLabel,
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

describe('formatWatchdogBtsTargetLabel', () => {
  it('formats known operators, stored names, and site-key fallbacks', () => {
    expect(
      formatWatchdogBtsTargetLabel('orange', 'uke:1111111111111111'),
    ).toBe('Orange · uke:1111111111111111')
    expect(
      formatWatchdogBtsTargetLabel('unknown', 'uke:1', 'Orange PL'),
    ).toBe('Orange PL · uke:1')
    expect(formatWatchdogBtsTargetLabel(null, 'uke:2')).toBe('uke:2')
    expect(
      formatWatchdogBtsTargetLabel('  ', 'uke:3', '  Operator  '),
    ).toBe('Operator')
    expect(formatWatchdogBtsTargetLabel('  ', 'uke:3')).toBe('uke:3')
    expect(formatWatchdogBtsTargetLabel('other', 'uke:4')).toBe(
      'Nieznana wartość · uke:4',
    )
  })

  it('does not resolve inherited keys as operator labels', () => {
    expect(formatWatchdogBtsTargetLabel('toString', 'uke:5')).toContain(
      'Nieznana wartość',
    )
  })
})
