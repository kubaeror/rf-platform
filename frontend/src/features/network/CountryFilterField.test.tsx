import { fireEvent, render, screen, waitFor } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { useState } from 'react'
import { describe, expect, it } from 'vitest'

import { CountryFilterField } from './CountryFilterField'

function CountryHarness({ initial }: { initial: string | null }) {
  const [value, setValue] = useState<string | null>(initial)
  return (
    <div>
      <CountryFilterField value={value} onChange={setValue} />
      <output data-testid="country-value">{value ?? ''}</output>
      <button type="button" onClick={() => setValue(null)}>
        external-clear
      </button>
      <button type="button" onClick={() => setValue('DE')}>
        external-replace
      </button>
    </div>
  )
}

async function waitPastDebounce() {
  await new Promise((resolve) => setTimeout(resolve, 350))
}

describe('CountryFilterField', () => {
  it('does not re-commit a stale debounced draft after an external clear', async () => {
    const user = userEvent.setup()
    render(<CountryHarness initial={null} />)
    const input = screen.getByLabelText('Kraj (ISO2)')
    const output = screen.getByTestId('country-value')

    await user.type(input, 'fr')
    await waitFor(() => expect(output).toHaveTextContent('FR'))

    await user.click(screen.getByRole('button', { name: 'external-clear' }))
    await waitFor(() => expect(input).toHaveValue(''))
    await waitFor(() => expect(output).toHaveTextContent(''))
    await waitPastDebounce()
    expect(output).toHaveTextContent('')
    expect(input).toHaveValue('')
  })

  it('does not re-commit a stale debounced draft after an external replace before the timer', async () => {
    render(<CountryHarness initial="FR" />)
    const input = screen.getByLabelText('Kraj (ISO2)')
    const output = screen.getByTestId('country-value')
    expect(input).toHaveValue('FR')

    fireEvent.change(input, { target: { value: 'de' } })
    fireEvent.click(screen.getByRole('button', { name: 'external-replace' }))
    expect(input).toHaveValue('DE')
    expect(output).toHaveTextContent('DE')

    await waitPastDebounce()
    expect(output).toHaveTextContent('DE')
    expect(input).toHaveValue('DE')
  })

  it('shows inline validation for invalid partial input without committing it', async () => {
    render(<CountryHarness initial={null} />)
    const input = screen.getByLabelText('Kraj (ISO2)')
    const output = screen.getByTestId('country-value')

    fireEvent.change(input, { target: { value: 'P1' } })
    await waitPastDebounce()

    expect(
      await screen.findByText('Podaj dwuliterowy kod kraju ISO2 (np. PL).'),
    ).toBeInTheDocument()
    expect(input).toHaveAttribute('aria-invalid', 'true')
    expect(output).toHaveTextContent('')
  })

  it('clears the country value and draft with the clear affordance', async () => {
    const user = userEvent.setup()
    render(<CountryHarness initial="FR" />)
    const input = screen.getByLabelText('Kraj (ISO2)')
    const output = screen.getByTestId('country-value')

    await user.click(
      screen.getByRole('button', { name: 'Wyczyść filtr kraju' }),
    )
    await waitFor(() => expect(input).toHaveValue(''))
    expect(output).toHaveTextContent('')
  })
})
