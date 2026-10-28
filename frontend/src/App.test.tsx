import { screen } from '@testing-library/react'
import { describe, expect, it } from 'vitest'

import App from './App'
import { renderWithProviders } from './test/render'

describe('App shell', () => {
  it('renders the dark RF Platform shell without errors', async () => {
    renderWithProviders(<App />, { route: '/map' })

    expect(await screen.findByTestId('app-shell')).toHaveAttribute(
      'data-theme',
      'dark',
    )
    expect(screen.getByRole('banner')).toBeInTheDocument()
    expect(
      screen.getByRole('heading', { name: 'RF Platform' }),
    ).toBeInTheDocument()
  })
})
