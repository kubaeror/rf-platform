import { render, screen } from '@testing-library/react'
import { describe, expect, it } from 'vitest'

import { Button } from '@/components/ui/button'
import { PageHeader } from '@/components/layout/page-header'

describe('PageHeader', () => {
  it('renders exactly one h1 with description, actions, and breadcrumbs slot', () => {
    render(
      <PageHeader
        title="Status danych"
        description="Podsumowanie świeżości źródeł."
        actions={<Button type="button">Odśwież</Button>}
        breadcrumbs={<span>Administracja / Status danych</span>}
      />,
    )

    const headings = screen.getAllByRole('heading', { level: 1 })
    expect(headings).toHaveLength(1)
    expect(headings[0]).toHaveTextContent('Status danych')
    expect(
      screen.getByText('Podsumowanie świeżości źródeł.'),
    ).toBeInTheDocument()
    expect(
      screen.getByRole('button', { name: 'Odśwież' }),
    ).toBeInTheDocument()
    expect(
      screen.getByText('Administracja / Status danych'),
    ).toBeInTheDocument()
  })

  it('renders only the title when optional slots are omitted', () => {
    render(<PageHeader title="BTS" />)

    expect(screen.getAllByRole('heading', { level: 1 })).toHaveLength(1)
    expect(
      screen.getByRole('heading', { level: 1, name: 'BTS' }),
    ).toBeInTheDocument()
  })
})
