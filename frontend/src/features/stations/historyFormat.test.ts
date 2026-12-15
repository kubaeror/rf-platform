import { describe, expect, it } from 'vitest'

import {
  formatChannelDiff,
  formatHistoryChange,
  historyActionLabel,
  historyFieldLabel,
  isKnownHistoryAction,
} from './historyFormat'

describe('history labels', () => {
  it('translates known actions and falls back for unknown codes', () => {
    expect(historyActionLabel('CREATED')).toBe('Utworzono')
    expect(historyActionLabel('MODIFIED')).toBe('Zmodyfikowano')
    expect(historyActionLabel('EXPIRED')).toBe('Wygasła')
    expect(historyActionLabel('REACTIVATED')).toBe('Reaktywowano')
    expect(historyActionLabel('SPLIT')).toBe('Inna zmiana')
    expect(isKnownHistoryAction('SPLIT')).toBe(false)
  })

  it('translates known fields and falls back for unknown codes', () => {
    expect(historyFieldLabel('station_name')).toBe('Nazwa stacji')
    expect(historyFieldLabel('freq_tx_hz')).toBe('Częstotliwość TX')
    expect(historyFieldLabel('operator_note')).toBe('Inne pole')
  })
})

describe('formatHistoryChange', () => {
  it('formats station fields with translated enum values and units', () => {
    expect(formatHistoryChange('status', undefined, 'EXPIRED')).toBe(
      'Status: Wygasła',
    )
    expect(formatHistoryChange('data_quality', 'MEDIUM', 'HIGH')).toBe(
      'Jakość danych: Średnia → Wysoka',
    )
    expect(formatHistoryChange('source_type', undefined, 'RRL')).toBe(
      'Źródło danych: Rejestr RRL (UKE)',
    )
    expect(formatHistoryChange('freq_tx_hz', undefined, 448_687_500)).toBe(
      'Częstotliwość TX: 448,6875 MHz',
    )
    expect(formatHistoryChange('valid_to', undefined, '2027-01-01')).toBe(
      'Ważne do: 01.01.2027',
    )
  })

  it('formats nulls, booleans and missing values without JSON or [object Object]', () => {
    expect(formatHistoryChange('operator_name', null, 'Operator A')).toBe(
      'Operator: Operator A',
    )
    expect(formatHistoryChange('permit_number', 'RRL/1', null)).toBe(
      'Numer pozwolenia: usunięto (RRL/1)',
    )
    expect(formatHistoryChange('operator_name', null, null)).toBe(
      'Operator: brak',
    )
    expect(formatHistoryChange('is_digital', false, true)).toBe(
      'Kanał cyfrowy: nie → tak',
    )
    expect(formatHistoryChange('is_digital', undefined, false)).toBe(
      'Kanał cyfrowy: nie',
    )

    const output = formatHistoryChange('location', undefined, {
      lat: 52.2297,
      lon: 21.0122,
    })
    expect(output).toBe('Lokalizacja: 52,2297, 21,0122')
    expect(output).not.toContain('[object Object]')
    expect(output).not.toContain('{')
  })

  it('handles nested objects and arrays recursively without raw keys', () => {
    const nested = formatHistoryChange('location', undefined, {
      channel_key: 'chan-a',
      status: 'ACTIVE',
      extras: { note: 'hello' },
    })

    expect(nested).not.toContain('[object Object]')
    expect(nested).not.toContain('channel_key')
    expect(nested).not.toContain('status')
    expect(nested).toContain('Klucz kanału: chan-a')
    expect(nested).toContain('Status: Aktywna')
    expect(nested).toContain('hello')

    const array = formatHistoryChange('network_type', undefined, [
      'FM',
      'DMR',
    ])
    expect(array).toBe('Sieć: FM, DMR')
  })

  it('handles before/after wrapper objects and unknown fields', () => {
    expect(
      formatHistoryChange('station_name', undefined, {
        before: 'Alpha',
        after: 'Beta',
      }),
    ).toBe('Nazwa stacji: Alpha → Beta')

    const unknown = formatHistoryChange('custom_code', 'a', 'b')
    expect(unknown).toBe('Inne pole: a → b')
    expect(unknown).not.toContain('custom_code')
  })

  it('delegates channel diffs for the channels field', () => {
    const output = formatHistoryChange('channels', undefined, {
      added: ['chan-c'],
      removed: ['chan-a'],
      changed: ['chan-b'],
    })

    expect(output).toContain('Kanały:')
    expect(output).toContain('Dodane kanały: chan-c')
    expect(output).toContain('Usunięte kanały: chan-a')
    expect(output).toContain('Zmienione kanały: chan-b')
    expect(output).not.toContain('channels')
  })
})

describe('formatChannelDiff', () => {
  it('formats added, removed and changed channel entries', () => {
    const output = formatChannelDiff({
      added: ['chan-c'],
      removed: ['chan-a'],
      changed: ['chan-b'],
    })

    expect(output).toContain('Dodane kanały: chan-c')
    expect(output).toContain('Usunięte kanały: chan-a')
    expect(output).toContain('Zmienione kanały: chan-b')
    expect(output).not.toContain('"')
    expect(output).not.toContain('{')
  })

  it('formats channel objects without raw field names or JSON', () => {
    const output = formatChannelDiff({
      channel_key: 'chan-a',
      freq_tx_hz: 145_500_000,
      modulation: 'FM',
      channel_role: 'TX',
      status: 'EXPIRED',
    })

    expect(output).toBe(
      'chan-a (145,500 MHz, FM, Nadawcza, Wygasła)',
    )
    expect(output).not.toContain('freq_tx_hz')
    expect(output).not.toContain('channel_role')
    expect(output).not.toContain('[object Object]')
  })

  it('handles arrays, nested changed objects and field-change entries', () => {
    expect(
      formatChannelDiff([
        { channel_key: 'chan-a', status: 'EXPIRED' },
        'chan-b',
      ]),
    ).toBe('chan-a (Wygasła), chan-b')

    expect(
      formatChannelDiff({
        channel_key: 'chan-a',
        before: { status: 'ACTIVE' },
        after: { status: 'EXPIRED' },
      }),
    ).toBe('chan-a: Status: Aktywna → Wygasła')

    expect(
      formatChannelDiff({
        channel_key: 'chan-a',
        before: { modulation: 'FM' },
        after: { modulation: 'AM' },
      }),
    ).toBe('chan-a: Modulacja: FM → AM')

    expect(
      formatChannelDiff({ field: 'status', before: 'ACTIVE', after: 'EXPIRED' }),
    ).toBe('Status: Aktywna → Wygasła')
  })

  it('formats unknown object fields with a Polish fallback and never [object Object]', () => {
    const output = formatChannelDiff({
      channel_key: 'chan-a',
      mystery_field: { nested: true },
    })

    expect(output).toContain('chan-a')
    expect(output).not.toContain('[object Object]')
    expect(output).not.toContain('mystery_field')
    expect(formatChannelDiff(null)).toBe('Brak zmian kanałów.')
  })
})
