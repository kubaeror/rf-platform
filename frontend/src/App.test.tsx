import { screen } from '@testing-library/react'
import { describe, expect, it } from 'vitest'

import App from './App'
import { renderWithProviders } from './test/render'

describe('App shell', () => {
  it('renders the RF Platform shell without errors', async () => {
    renderWithProviders(<App />, { route: '/map' })

    expect(await screen.findByTestId('app-shell')).toHaveAttribute(
      'data-theme',
      'light',
    )
    expect(screen.getByRole('banner')).toBeInTheDocument()
    expect(
      screen.getByRole('heading', { name: 'RF Platform' }),
    ).toBeInTheDocument()
  })
})
