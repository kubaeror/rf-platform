import { describe, expect, it } from 'vitest'

import {
  formatJsonSummary,
  formatLegalForm,
  formatNumberingService,
  formatNumberingZone,
} from './openDataFormat'
import type { NumberingPlan } from '@/types/api'

function makePlan(overrides: Partial<NumberingPlan> = {}): NumberingPlan {
  return {
    id: 1,
    source: 'UKE_NUMBERING',
    external_id: 'NP-1',
    category: 'PSTN',
    number_raw: '12(5,7)',
    number_prefix: '12',
    number_pattern: '12xxxxx',
    number_kind: null,
    provider_id: 'P-1',
    provider_name: 'Orange Polska',
    zone_ab: '2',
    zone_name: 'Strefa 2',
    zone_symbol: 'Z2',
    numbering_area: null,
    number_type: null,
    service_code: 'S1',
    service_description: 'Telefonia stacjonarna',
    service_entity: null,
    network: null,
    location: null,
    date_added: null,
    date_deleted: null,
    modified_at: null,
    license: 'CC0 1.0',
    attribution: 'Urząd Komunikacji Elektronicznej',
    confidence: 'HIGH',
    ...overrides,
  }
}

describe('openDataFormat', () => {
  it('summarizes legal form plain strings and raw JSON into readable Polish', () => {
    expect(formatLegalForm('spółka akcyjna')).toBe('spółka akcyjna')
    expect(
      formatLegalForm('{"nazwa":"Spółka z ograniczoną odpowiedzialnością"}'),
    ).toBe('Spółka z ograniczoną odpowiedzialnością')
    expect(
      formatLegalForm(
        '{"forma_prawna":"spółka akcyjna","kod":"SA"}',
      ),
    ).toBe('spółka akcyjna')
    expect(
      formatLegalForm({ label: 'Spółdzielnia', code: 'SPD' }),
    ).toBe('Spółdzielnia')
    expect(formatLegalForm('   ')).toBe('—')
    expect(formatLegalForm(null)).toBe('—')
  })

  it('never exposes raw JSON syntax for services and networks', () => {
    expect(formatJsonSummary(['PSTN', 'VOIP'])).toBe('PSTN, VOIP')
    expect(
      formatJsonSummary({ PSTN: true, VOIP: false, M2M: true }),
    ).toBe('PSTN, M2M')

    const nested = formatJsonSummary([
      { label: 'Telefonia stacjonarna' },
      { usluga: 'Dostęp do internetu' },
    ])
    expect(nested).toContain('Telefonia stacjonarna')
    expect(nested).toContain('Dostęp do internetu')
    for (const char of ['{', '}', '[', ']', '"']) {
      expect(nested).not.toContain(char)
    }

    const stringSummary = formatJsonSummary('{"telefonia":"PSTN"}')
    for (const char of ['{', '}', '[', ']', '"']) {
      expect(stringSummary).not.toContain(char)
    }
    expect(formatJsonSummary([])).toBe('—')
    expect(formatJsonSummary({})).toBe('—')
    expect(formatJsonSummary(null)).toBe('—')
  })

  it('translates numbering zones and service codes with readable fallbacks', () => {
    expect(formatNumberingZone(makePlan())).toBe('Strefa 2')
    expect(
      formatNumberingZone(
        makePlan({ zone_name: null, zone_ab: '7', zone_symbol: 'Z7' }),
      ),
    ).toBe('Strefa 7')
    expect(
      formatNumberingZone(
        makePlan({ zone_name: null, zone_ab: null, zone_symbol: 'Z4' }),
      ),
    ).toBe('Strefa 4')
    expect(
      formatNumberingZone(
        makePlan({ zone_name: null, zone_ab: null, zone_symbol: null }),
      ),
    ).toBe('—')

    expect(formatNumberingService(makePlan())).toBe('Telefonia stacjonarna')
    expect(
      formatNumberingService(
        makePlan({ service_description: null, service_code: 'S1' }),
      ),
    ).not.toBe('S1')
    expect(formatNumberingService(makePlan({ service_description: null, service_code: 'S1' }))).toBe(
      'Usługa telefoniczna',
    )
    expect(
      formatNumberingService(
        makePlan({
          service_description: null,
          service_code: null,
          service_entity: 'Orange Polska',
        }),
      ),
    ).toBe('Orange Polska')
    expect(
      formatNumberingService(
        makePlan({
          service_description: null,
          service_code: 'UNKNOWN',
          service_entity: null,
        }),
      ),
    ).toBe('Nieznana wartość')
  })
})
