import { render, screen, within } from '@testing-library/react'
import { describe, expect, it, vi } from 'vitest'

import { ExternalSourcesPage } from './ExternalSourcesPage'
import { EXTERNAL_SOURCES } from './externalSources'

describe('ExternalSourcesPage', () => {
  it('lists all 11 external link sources with their status and scope', () => {
    render(<ExternalSourcesPage />)

    expect(
      screen.getByRole('heading', { name: 'Linki zewnętrzne' }),
    ).toBeInTheDocument()

    const cards = screen.getAllByTestId('external-source-card')
    expect(cards).toHaveLength(11)
    expect(cards).toHaveLength(EXTERNAL_SOURCES.length)

    for (const source of EXTERNAL_SOURCES) {
      const name = screen.getByText(source.name)
      const card = name.closest('[data-testid="external-source-card"]')
      expect(card).not.toBeNull()
      expect(
        within(card as HTMLElement).getByTestId('external-source-status'),
      ).toHaveTextContent(source.statusLabel)
      expect(
        within(card as HTMLElement).getByText(source.scope),
      ).toBeInTheDocument()
    }
  })

  it('shows the status summary counts', () => {
    render(<ExternalSourcesPage />)

    expect(screen.getByText('Oczekuje na zgodę: 7')).toBeInTheDocument()
    expect(screen.getByText('Odroczone: 2')).toBeInTheDocument()
    expect(screen.getByText('Odrzucone: 2')).toBeInTheDocument()
  })

  it('opens original services in a new tab with a safe rel', () => {
    render(<ExternalSourcesPage />)

    for (const source of EXTERNAL_SOURCES) {
      const link = screen.getByRole('link', {
        name: `Otwórz ${source.name} w nowej karcie`,
      })
      expect(link).toHaveAttribute('href', source.url)
      expect(link).toHaveAttribute('target', '_blank')
      expect(link).toHaveAttribute('rel', 'noopener noreferrer')
    }
  })

  it('is a static page and never requests the sources', () => {
    const fetchSpy = vi.spyOn(globalThis, 'fetch')
    render(<ExternalSourcesPage />)
    expect(fetchSpy).not.toHaveBeenCalled()
    fetchSpy.mockRestore()
  })
})
