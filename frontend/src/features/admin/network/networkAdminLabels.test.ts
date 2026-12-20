import { describe, expect, it } from 'vitest'

import {
  adminRouteTypeLabel,
  conflictEntityStatusLabel,
  conflictReasonLabel,
  curationEntityTypeLabel,
  formatCurationActor,
  importKindLabel,
  recordCountKeyLabel,
  summarizeRecordCounts,
} from './networkAdminLabels'

describe('network admin Polish labels', () => {
  it('maps every backend conflict reason and falls back safely', () => {
    expect(conflictReasonLabel('SAME_COUNTRY_NORMALIZED_NAME')).toBe(
      'Ta sama nazwa po normalizacji w kraju',
    )
    expect(conflictReasonLabel('WITHIN_10KM')).toBe('Odległość do 10 km')
    expect(
      conflictReasonLabel('SAME_COUNTRY_NORMALIZED_NAME_AND_CITY'),
    ).toBe('Ta sama nazwa i miasto po normalizacji w kraju')
    expect(conflictReasonLabel('WITHIN_200M')).toBe('Odległość do 200 m')
    expect(conflictReasonLabel('SAME_NORMALIZED_NAME_AND_TYPE')).toBe(
      'Ta sama nazwa i typ po normalizacji',
    )
    expect(conflictReasonLabel('UNKNOWN_REASON')).toBe('Nieznany powód')
    expect(conflictReasonLabel('UNKNOWN_REASON')).not.toContain(
      'UNKNOWN_REASON',
    )
  })

  it('maps every curation entity type and falls back safely', () => {
    expect(curationEntityTypeLabel('CITY')).toBe('Miasto')
    expect(curationEntityTypeLabel('FACILITY')).toBe('Obiekt')
    expect(curationEntityTypeLabel('IXP')).toBe('IXP')
    expect(curationEntityTypeLabel('OPERATOR')).toBe('Operator')
    expect(curationEntityTypeLabel('ROUTE')).toBe('Trasa')
    expect(curationEntityTypeLabel('LANDING')).toBe('Punkt lądowania')
    expect(curationEntityTypeLabel('ASN')).toBe('ASN')
    expect(curationEntityTypeLabel('CONFLICT')).toBe('Konflikt')
    expect(curationEntityTypeLabel('MYSTERY')).toBe('Nieznana encja')
    expect(curationEntityTypeLabel('MYSTERY')).not.toContain('MYSTERY')
  })

  it('maps import kinds, record-count keys and route types without raw codes', () => {
    expect(importKindLabel('INGEST')).toBe('Import danych')
    expect(importKindLabel('CITIES')).toBe('Miasta')
    expect(importKindLabel('PERFORMANCE')).toBe('Wydajność')
    expect(importKindLabel('ROUTING')).toBe('Routing')
    expect(importKindLabel('COVERAGE')).toBe('Pokrycie')
    expect(importKindLabel('ENERGY')).toBe('Energia')
    expect(importKindLabel('mystery')).toBe('Nieznany import')

    expect(recordCountKeyLabel('routes')).toBe('Trasy')
    expect(recordCountKeyLabel('facilities')).toBe('Obiekty')
    expect(recordCountKeyLabel('ixps')).toBe('IXP')
    expect(recordCountKeyLabel('my_secret_key')).toBe('Nieznany wskaźnik')
    expect(recordCountKeyLabel('my_secret_key')).not.toContain(
      'my_secret_key',
    )

    expect(adminRouteTypeLabel('SUBMARINE_CABLE')).toBe('Kabel podmorski')
    expect(adminRouteTypeLabel('TERRESTRIAL_FIBER')).toBe(
      'Światłowód lądowy',
    )
    expect(adminRouteTypeLabel('MYSTERY')).toBe('Nieznany typ')
  })

  it('maps route UNDER_CONSTRUCTION and keeps other statuses safe', () => {
    expect(conflictEntityStatusLabel('ROUTE', 'UNDER_CONSTRUCTION')).toBe(
      'W budowie',
    )
    expect(conflictEntityStatusLabel('ROUTE', 'ACTIVE')).toBe('Aktywny')
    expect(conflictEntityStatusLabel('ROUTE', 'MYSTERY')).toBe(
      'Nieznana wartość',
    )
    expect(conflictEntityStatusLabel('ROUTE', 'MYSTERY')).not.toContain(
      'MYSTERY',
    )
    expect(conflictEntityStatusLabel('FACILITY', 'ACTIVE')).toBe('Aktywne')
    expect(conflictEntityStatusLabel('CITY', 'MYSTERY')).toBe(
      'Nieznana wartość',
    )
    expect(conflictEntityStatusLabel('CITY', 'MYSTERY')).not.toContain(
      'MYSTERY',
    )
  })

  it('summarizes record counts safely without raw keys or JSON values', () => {
    const summary = summarizeRecordCounts({
      routes: 1234,
      facilities: 2,
      unknown_key: { secret: 'raw-json' },
      flag: true,
    })
    expect(summary).toContain('Trasy:')
    expect(summary).toContain('Obiekty: 2')
    expect(summary).toContain('Nieznany wskaźnik')
    expect(summary).toContain('Tak')
    expect(summary).not.toContain('routes')
    expect(summary).not.toContain('facilities')
    expect(summary).not.toContain('unknown_key')
    expect(summary).not.toContain('raw-json')
  })

  it('formats the actor without exposing the full UUID', () => {
    const actor = formatCurationActor(
      '00000000-0000-4000-8000-000000000001',
    )
    expect(actor).toBe('Administrator (00000000…)')
    expect(actor).not.toContain('0000-0000-4000')
    expect(actor).not.toContain('000000000001')
    expect(formatCurationActor(null)).toBe('—')
    expect(formatCurationActor('   ')).toBe('—')
  })
})
