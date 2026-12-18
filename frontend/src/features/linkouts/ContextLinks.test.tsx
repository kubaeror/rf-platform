import { render, screen, within } from '@testing-library/react'
import { describe, expect, it } from 'vitest'

import { ContextLinks } from './ContextLinks'

describe('ContextLinks', () => {
  it('renders the Polish external links section with safe new-tab links', () => {
    render(
      <ContextLinks lat={52.2297} lon={21.0122} zoom={11} headingLevel={3} />,
    )

    const section = screen.getByTestId('context-links')
    expect(section.tagName).toBe('SECTION')
    expect(screen.getByRole('heading', { level: 3, name: 'Linki zewnętrzne' }))
      .toBeInTheDocument()
    expect(section).toHaveAttribute('aria-label', 'Linki zewnętrzne')

    const links = within(section).getAllByRole('link')
    expect(links).toHaveLength(9)
    for (const link of links) {
      expect(link).toHaveAttribute('target', '_blank')
      expect(link).toHaveAttribute('rel', 'noopener noreferrer')
      expect(link).toHaveAttribute(
        'aria-label',
        expect.stringContaining('(otwiera nową kartę)'),
      )
      expect(link).toHaveAttribute('href', expect.stringMatching(/^https:\/\//))
      expect(link.querySelector('svg')).not.toBeNull()
      expect(link.className).toContain('break-words')
      expect(link.className).toContain('pointer-coarse:min-h-11')
    }

    expect(
      within(section).getByRole('link', {
        name: 'GPSJam — zakłócenia GNSS (otwiera nową kartę)',
      }),
    ).toHaveAttribute(
      'href',
      'https://gpsjam.org/?lat=52.22970&lon=21.01220&z=11',
    )
  })

  it('hides the section without valid coordinates', () => {
    const { rerender } = render(
      <ContextLinks lat={null} lon={21.0122} />,
    )
    expect(screen.queryByTestId('context-links')).not.toBeInTheDocument()
    expect(screen.queryByText('Linki zewnętrzne')).not.toBeInTheDocument()

    rerender(<ContextLinks lat={Number.NaN} lon={21.0122} />)
    expect(screen.queryByTestId('context-links')).not.toBeInTheDocument()

    rerender(<ContextLinks lat={95} lon={21.0122} />)
    expect(screen.queryByTestId('context-links')).not.toBeInTheDocument()
  })

  it('supports custom heading levels and accessible labels', () => {
    render(
      <ContextLinks
        lat={50.0647}
        lon={19.945}
        heading="Linki zewnętrzne"
        headingLevel={4}
        ariaLabel="Linki zewnętrzne dla punktu"
      />,
    )

    expect(
      screen.getByRole('heading', { level: 4, name: 'Linki zewnętrzne' }),
    ).toBeInTheDocument()
    expect(screen.getByTestId('context-links')).toHaveAttribute(
      'aria-label',
      'Linki zewnętrzne dla punktu',
    )
  })
})
