import { screen, waitFor } from '@testing-library/react'
import { http, HttpResponse } from 'msw'
import { describe, expect, it } from 'vitest'

import { PreferencesProvider } from '@/features/preferences/PreferencesProvider'
import { server } from '@/test/msw'
import { renderWithProviders } from '@/test/render'

import {
  formatDistanceKm,
  formatDistanceMeters,
  formatFrequencyHz,
  formatKm,
} from './format'
import { useFormat } from './useFormat'

function FormatProbe() {
  const { formatFrequencyHz: frequency, formatKm: distance, formatDistanceMeters } =
    useFormat()

  return (
    <div>
      <output data-testid="frequency">{frequency(2_400_000_000)}</output>
      <output data-testid="distance">{distance(10)}</output>
      <output data-testid="distance-meters">{formatDistanceMeters(500)}</output>
    </div>
  )
}

describe('formatFrequencyHz preferences', () => {
  it('keeps the existing auto format and forces MHz', () => {
    expect(formatFrequencyHz(145_850_000)).toBe('145,850 MHz')
    expect(formatFrequencyHz(145_850_000, 'auto')).toBe('145,850 MHz')
    expect(formatFrequencyHz(145_850_000, 'mhz')).toBe('145,850 MHz')
    expect(formatFrequencyHz(448_687_500, 'mhz')).toBe('448,6875 MHz')
    expect(formatFrequencyHz(null, 'mhz')).toBe('—')
    expect(formatFrequencyHz(Number.NaN, 'mhz')).toBe('—')
  })

  it('forces GHz with Polish decimal separators', () => {
    expect(formatFrequencyHz(2_400_000_000, 'ghz')).toBe('2,4 GHz')
    expect(formatFrequencyHz(145_850_000, 'ghz')).toBe('0,146 GHz')
    expect(formatFrequencyHz(null, 'ghz')).toBe('—')
  })
})

describe('formatDistanceKm preferences', () => {
  it('formats kilometres with the existing precision', () => {
    expect(formatDistanceKm(12.34)).toBe('12,3 km')
    expect(formatDistanceKm(12.34, 'km')).toBe('12,3 km')
    expect(formatKm(12.34)).toBe('12,3 km')
    expect(formatKm(12.34, 'km')).toBe('12,3 km')
    expect(formatDistanceKm(null)).toBe('—')
    expect(formatDistanceKm(Number.POSITIVE_INFINITY, 'mi')).toBe('—')
  })

  it('converts kilometres to miles using 1 mi = 1.609344 km', () => {
    expect(formatDistanceKm(10, 'mi')).toBe('6,2 mi')
    expect(formatDistanceKm(1.609344, 'mi')).toBe('1,0 mi')
    expect(formatKm(12.34, 'mi')).toBe('7,7 mi')
    expect(formatDistanceKm(0, 'mi')).toBe('0,0 mi')
  })

  it('handles metre distances in both units', () => {
    expect(formatDistanceMeters(500)).toBe('500,0 m')
    expect(formatDistanceMeters(500, 'km')).toBe('500,0 m')
    expect(formatDistanceMeters(1500, 'km')).toBe('1,5 km')
    expect(formatDistanceMeters(500, 'mi')).toBe('0,3 mi')
    expect(formatDistanceMeters(1500, 'mi')).toBe('0,9 mi')
    expect(formatDistanceMeters(10, 'mi')).toBe('<0,1 mi')
    expect(formatDistanceMeters(50, 'mi')).toBe('<0,1 mi')
    expect(formatDistanceMeters(0, 'mi')).toBe('0,0 mi')
    expect(formatDistanceMeters(160.9344, 'mi')).toBe('0,1 mi')
    expect(formatDistanceMeters(null, 'mi')).toBe('—')
  })
})

describe('useFormat', () => {
  it('follows the signed-in user preferences and starts from defaults', async () => {
    server.use(
      http.get('/api/v1/me/preferences', async () => {
        await new Promise((resolve) => setTimeout(resolve, 20))
        return HttpResponse.json({
          toast_enabled: true,
          sound_enabled: false,
          default_map_query: null,
          frequency_unit: 'ghz',
          distance_unit: 'mi',
          updated_at: '2026-12-14T12:00:00Z',
        })
      }),
    )

    renderWithProviders(
      <PreferencesProvider>
        <FormatProbe />
      </PreferencesProvider>,
    )

    expect(screen.getByTestId('frequency')).toHaveTextContent('2400,000 MHz')
    expect(screen.getByTestId('distance')).toHaveTextContent('10,0 km')

    await waitFor(() => {
      expect(screen.getByTestId('frequency')).toHaveTextContent('2,4 GHz')
      expect(screen.getByTestId('distance')).toHaveTextContent('6,2 mi')
      expect(screen.getByTestId('distance-meters')).toHaveTextContent('0,3 mi')
    })
  })
})
