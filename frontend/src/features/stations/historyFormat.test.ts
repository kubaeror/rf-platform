import { describe, expect, it } from 'vitest'

import {
  channelDiffRawCodes,
  formatChannelDiff,
  formatHistoryChange,
  historyActionLabel,
  historyChangeRawCodes,
  historyFieldLabel,
  isKnownHistoryAction,
  isKnownHistoryField,
  isIngestBookkeepingField,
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

  it('covers every persisted StationState and ChannelState field', () => {
    const persistedFields = [
      'business_key',
      'source_type',
      'source_record_id',
      'permit_number',
      'permit_status',
      'operator_name',
      'station_name',
      'station_kind',
      'network_type',
      'location',
      'location_name',
      'location_precision',
      'teryt_code',
      'coverage_radius_km',
      'point_b_location',
      'link_group_key',
      'link_length_km',
      'link_bearing_deg',
      'callsign',
      'status',
      'valid_from',
      'valid_to',
      'first_seen_snapshot',
      'last_seen_snapshot',
      'last_confirmed_at',
      'data_quality',
      'occurrence_count',
      'source_dataset',
      'source_file',
      'source_url',
      'source_license',
      'retrieved_at',
      'channel_key',
      'freq_tx_hz',
      'freq_rx_hz',
      'bandwidth_hz',
      'emission_code',
      'modulation',
      'is_digital',
      'modulation_source',
      'erp_dbw',
      'erp_watts',
      'eirp_dbm',
      'antenna_height_agl',
      'azimuth_deg',
      'elevation_deg',
      'antenna_gain_db',
      'polarization',
      'channel_role',
    ]

    for (const field of persistedFields) {
      expect(isKnownHistoryField(field), field).toBe(true)
      expect(historyFieldLabel(field), field).not.toBe('Inne pole')
    }

    expect(historyFieldLabel('source_url')).toBe('Adres źródłowy')
    expect(historyFieldLabel('retrieved_at')).toBe('Data pobrania')
    expect(historyFieldLabel('first_seen_snapshot')).toBe('Pierwsza migawka')
    expect(historyFieldLabel('last_seen_snapshot')).toBe('Ostatnia migawka')
    expect(historyFieldLabel('last_confirmed_at')).toBe(
      'Ostatnie potwierdzenie',
    )
    expect(historyFieldLabel('modulation_source')).toBe(
      'Źródło modulacji',
    )
    expect(isIngestBookkeepingField('retrieved_at')).toBe(true)
    expect(isIngestBookkeepingField('last_confirmed_at')).toBe(true)
    expect(isIngestBookkeepingField('station_name')).toBe(false)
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

  it('renders unknown enums with the Polish fallback and keeps raw code separately', () => {
    expect(formatHistoryChange('status', undefined, 'SUSPENDED')).toBe(
      'Status: Nieznana wartość',
    )
    expect(formatHistoryChange('status', 'ACTIVE', 'SUSPENDED')).toBe(
      'Status: Aktywna → Nieznana wartość',
    )
    expect(formatHistoryChange('status', undefined, 'SUSPENDED')).not.toContain(
      'SUSPENDED',
    )
    expect(historyChangeRawCodes('status', undefined, 'SUSPENDED')).toEqual({
      fields: [],
      enumValues: ['SUSPENDED'],
    })
    expect(
      historyChangeRawCodes('location', undefined, {
        status: 'SUSPENDED',
        extras: 'x',
      }),
    ).toEqual({
      fields: ['extras'],
      enumValues: ['SUSPENDED'],
    })
  })

  it('formats persisted ingest metadata fields with Polish labels', () => {
    expect(
      formatHistoryChange(
        'retrieved_at',
        undefined,
        '2026-10-05T08:30:00',
      ),
    ).toBe('Data pobrania: 05.10.2026 08:30')
    expect(
      formatHistoryChange(
        'last_confirmed_at',
        undefined,
        '2026-10-05T08:30:00',
      ),
    ).toBe('Ostatnie potwierdzenie: 05.10.2026 08:30')
    expect(
      formatHistoryChange('last_seen_snapshot', undefined, '2026-09-30'),
    ).toBe('Ostatnia migawka: 30.09.2026')
    expect(formatHistoryChange('occurrence_count', undefined, 2)).toBe(
      'Liczba wystąpień: 2',
    )
    expect(
      formatHistoryChange('business_key', undefined, 'RRL:1070:ABC'),
    ).toBe('Klucz biznesowy: RRL:1070:ABC')
    expect(
      formatHistoryChange('source_record_id', undefined, 'RRL/1'),
    ).toBe('Identyfikator rekordu źródłowego: RRL/1')
    expect(
      formatHistoryChange('source_dataset', undefined, '1070'),
    ).toBe('Zestaw danych źródłowych: 1070')
    expect(
      formatHistoryChange('source_file', undefined, 'rrl.xlsx'),
    ).toBe('Plik źródłowy: rrl.xlsx')
    expect(
      formatHistoryChange(
        'source_url',
        undefined,
        'https://example.test/rrl.xlsx',
      ),
    ).toBe('Adres źródłowy: https://example.test/rrl.xlsx')
    expect(
      formatHistoryChange('source_license', undefined, 'CC BY 4.0'),
    ).toBe('Licencja źródłowa: CC BY 4.0')
    expect(
      formatHistoryChange('modulation_source', undefined, 'INFERRED'),
    ).toBe('Źródło modulacji: Wnioskowana')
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
      extra_note: 'tajne',
    })

    expect(output).toContain('chan-a')
    expect(output).toContain('tak')
    expect(output).toContain('tajne')
    expect(output).not.toContain('[object Object]')
    expect(output).not.toContain('mystery_field')
    expect(output).not.toContain('extra_note')
    expect(formatChannelDiff(null)).toBe('Brak zmian kanałów.')
  })

  it('preserves remaining known and unknown fields on a defensive channel entry', () => {
    const entry = {
      channel_key: 'chan-a',
      status: 'SUSPENDED',
      bandwidth_hz: 12_500_000,
      mystery_field: 'tajne',
    }

    expect(formatChannelDiff(entry)).toBe(
      'chan-a (Nieznana wartość); Szerokość pasma: 12,500 MHz; Inne pole: tajne',
    )
    expect(channelDiffRawCodes(entry)).toEqual({
      fields: ['mystery_field'],
      enumValues: ['SUSPENDED'],
    })
    expect(formatChannelDiff({ channel_key: 'chan-a' })).toBe('chan-a')
  })
})
