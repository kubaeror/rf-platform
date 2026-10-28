import { screen } from '@testing-library/react'
import { describe, expect, it } from 'vitest'

import App from './App'
import { renderWithProviders } from './test/render'

describe('App shell', () => {
  it('renders the dark RF Platform shell without errors', () => {
    renderWithProviders(<App />, { route: '/map' })

    expect(screen.getByTestId('app-shell')).toHaveAttribute('data-theme', 'dark')
    expect(screen.getByRole('banner')).toBeInTheDocument()
    expect(screen.getByRole('heading', { name: 'RF Platform' })).toBeInTheDocument()
  })
})
