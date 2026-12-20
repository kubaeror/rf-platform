import { screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { HttpResponse, http } from 'msw'
import { useLocation } from 'react-router-dom'
import { afterEach, beforeAll, describe, expect, it, vi } from 'vitest'

import { server } from '@/test/msw'
import { renderWithProviders } from '@/test/render'

import { FacilityList } from './FacilityList'
import { makeFacility, makePage } from './testFixtures'

function LocationProbe() {
  return <output data-testid="facility-list-location">{useLocation().search}</output>
}

beforeAll(() => {
  Element.prototype.hasPointerCapture = () => false
  Element.prototype.setPointerCapture = () => {}
  Element.prototype.releasePointerCapture = () => {}
  Element.prototype.scrollIntoView = () => {}
})

afterEach(() => {
  vi.restoreAllMocks()
})

describe('FacilityList', () => {
  it('opens facility details via the URL while preserving filters and pagination', async () => {
    const user = userEvent.setup()
    server.use(
      http.get('/api/infra/v1/network/facilities', () =>
        HttpResponse.json(makePage([makeFacility()], 120, 50)),
      ),
    )

    renderWithProviders(
      <>
        <FacilityList />
        <LocationProbe />
      </>,
      {
        route:
          '/network?tab=facilities&country=PL&q=Test&operator=Test&type=DATACENTER&status=ACTIVE&page=2',
      },
    )

    const row = await screen.findByTestId('network-facility-row')
    expect(within(row).getByText('Test Data Center A')).toBeInTheDocument()
    await user.click(
      within(row).getByRole('button', { name: 'Szczegóły' }),
    )

    await waitFor(() => {
      const params = new URLSearchParams(
        screen.getByTestId('facility-list-location').textContent ?? '',
      )
      expect(params.get('tab')).toBe('facilities')
      expect(params.get('facility')).toBe('100')
      expect(params.get('country')).toBe('PL')
      expect(params.get('q')).toBe('Test')
      expect(params.get('operator')).toBe('Test')
      expect(params.get('type')).toBe('DATACENTER')
      expect(params.get('status')).toBe('ACTIVE')
      expect(params.get('page')).toBe('2')
    })
  })
})
