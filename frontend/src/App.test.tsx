import { screen } from '@testing-library/react'
import { describe, expect, it } from 'vitest'

import App from './App'
import { renderWithProviders } from './test/render'

describe('App shells', () => {
  it('renders the map shell and full-area map on /map without a side panel', async () => {
    renderWithProviders(<App />, { route: '/map' })

    expect(await screen.findByTestId('map-shell')).toHaveAttribute(
      'data-theme',
      'light',
    )
    expect(await screen.findByTestId('map-page')).toBeInTheDocument()
    expect(screen.getByRole('banner')).toBeInTheDocument()
    expect(screen.queryByTestId('side-panel')).not.toBeInTheDocument()
    expect(
      screen.queryByTestId('app-shell'),
    ).not.toBeInTheDocument()
  })

  it('renders the content shell on non-map routes without a side panel', async () => {
    renderWithProviders(<App />, { route: '/nie-istnieje' })

    expect(await screen.findByTestId('app-shell')).toHaveAttribute(
      'data-theme',
      'light',
    )
    expect(await screen.findByTestId('not-found')).toBeInTheDocument()
    expect(screen.queryByTestId('side-panel')).not.toBeInTheDocument()
    expect(screen.queryByTestId('map-shell')).not.toBeInTheDocument()
  })
})
