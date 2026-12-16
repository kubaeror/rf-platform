import { render, screen } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { useState } from 'react'
import { describe, expect, it, vi } from 'vitest'

import { Badge } from '../badge'
import { Button } from '../button'
import {
  Card,
  CardContent,
  CardFooter,
  CardHeader,
  CardTitle,
} from '../card'
import { Checkbox } from '../checkbox'
import { Field } from '../field'
import { Input } from '../input'
import { Skeleton } from '../skeleton'
import { Tabs, TabsContent, TabsList, TabsTrigger } from '../tabs'

describe('Button', () => {
  it('activates with click and keyboard and exposes its accessible name', async () => {
    const user = userEvent.setup()
    const onClick = vi.fn()

    render(<Button onClick={onClick}>Zapisz</Button>)

    const button = screen.getByRole('button', { name: 'Zapisz' })
    await user.click(button)
    button.focus()
    await user.keyboard('{Enter}')

    expect(onClick).toHaveBeenCalledTimes(2)
  })

  it('does not activate when disabled', async () => {
    const user = userEvent.setup()
    const onClick = vi.fn()

    render(
      <Button disabled onClick={onClick}>
        Zapisz
      </Button>,
    )

    const button = screen.getByRole('button', { name: 'Zapisz' })
    expect(button).toBeDisabled()
    await user.click(button)
    expect(onClick).not.toHaveBeenCalled()
  })

  it('supports asChild by rendering the child as the interactive element', async () => {
    const user = userEvent.setup()
    const onClick = vi.fn()

    render(
      <Button asChild variant="outline">
        <a
          href="/map"
          onClick={(event) => {
            event.preventDefault()
            onClick()
          }}
        >
          Otwórz mapę
        </a>
      </Button>,
    )

    const link = screen.getByRole('link', { name: 'Otwórz mapę' })
    expect(link).toHaveAttribute('href', '/map')
    expect(screen.queryByRole('button')).not.toBeInTheDocument()

    await user.click(link)
    expect(onClick).toHaveBeenCalledTimes(1)
  })
})

describe('Input', () => {
  it('accepts text, forwards aria-invalid, and uses 16px mobile text', async () => {
    const user = userEvent.setup()
    const onChange = vi.fn()

    render(
      <Input aria-label="Nazwa" aria-invalid="true" onChange={onChange} />,
    )

    const input = screen.getByRole('textbox', { name: 'Nazwa' })
    expect(input).toHaveAttribute('aria-invalid', 'true')
    expect(input).toHaveClass(
      'text-base',
      'md:text-sm',
      'pointer-coarse:min-h-11',
      'pointer-coarse:min-w-11',
    )

    await user.type(input, 'abc')
    expect(onChange).toHaveBeenCalled()
  })

  it('supports sm and md sizes', () => {
    render(
      <>
        <Input aria-label="Mały" size="sm" />
        <Input aria-label="Średni" size="md" />
      </>,
    )

    expect(screen.getByRole('textbox', { name: 'Mały' })).toHaveAttribute(
      'data-size',
      'sm',
    )
    expect(screen.getByRole('textbox', { name: 'Średni' })).toHaveAttribute(
      'data-size',
      'md',
    )
  })

  it('does not accept input when disabled', async () => {
    const user = userEvent.setup()

    render(<Input aria-label="Nazwa" disabled />)

    const input = screen.getByRole('textbox', { name: 'Nazwa' })
    expect(input).toBeDisabled()
    await user.type(input, 'abc')
    expect(input).toHaveValue('')
  })
})

describe('Field', () => {
  it('associates label, hint, and error and marks the control invalid', () => {
    render(
      <Field
        id="email"
        label="E-mail"
        hint="Podaj adres e-mail"
        error="Nieprawidłowy adres"
        required
      >
        {(control) => <Input {...control} type="email" />}
      </Field>,
    )

    const input = screen.getByRole('textbox', { name: 'E-mail' })
    expect(input).toHaveAttribute('id', 'email')
    expect(input).toHaveAttribute('aria-invalid', 'true')
    expect(input).toHaveAttribute('aria-required', 'true')
    expect(input).toBeRequired()
    expect(input).toHaveAccessibleDescription(
      'Podaj adres e-mail Nieprawidłowy adres',
    )
    expect(screen.getByText('Podaj adres e-mail')).toHaveAttribute(
      'id',
      'email-hint',
    )

    const error = screen.getByRole('alert')
    expect(error).toHaveTextContent('Nieprawidłowy adres')
    expect(error).toHaveAttribute('id', 'email-error')
    expect(screen.getByText('E-mail').closest('label')).toHaveAttribute(
      'for',
      'email',
    )
  })

  it('supports a legacy error id while keeping the control id separate', () => {
    render(
      <Field
        id="legacy-lat"
        errorId="legacy-latitude-error"
        label="Szerokość geograficzna"
        error="Nieprawidłowa szerokość"
      >
        {(control) => <Input {...control} />}
      </Field>,
    )

    const input = screen.getByRole('textbox', {
      name: 'Szerokość geograficzna',
    })
    expect(input).toHaveAttribute('id', 'legacy-lat')
    expect(input).toHaveAttribute(
      'aria-describedby',
      'legacy-latitude-error',
    )
    const error = screen.getByRole('alert')
    expect(error).toHaveAttribute('id', 'legacy-latitude-error')
    expect(error).toHaveTextContent('Nieprawidłowa szerokość')
  })

  it('links only the hint and omits aria-invalid when there is no error', () => {
    render(
      <Field id="name" label="Nazwa" hint="Widoczna na mapie">
        {(control) => <Input {...control} />}
      </Field>,
    )

    const input = screen.getByRole('textbox', { name: 'Nazwa' })
    expect(input).not.toHaveAttribute('aria-invalid')
    expect(input).not.toHaveAttribute('aria-required')
    expect(input).not.toBeRequired()
    expect(input).toHaveAccessibleDescription('Widoczna na mapie')
    expect(screen.queryByRole('alert')).not.toBeInTheDocument()
  })

  it('omits aria attributes when there is no hint or error', () => {
    render(
      <Field id="plain" label="Proste pole">
        {(control) => <Input {...control} />}
      </Field>,
    )

    const input = screen.getByRole('textbox', { name: 'Proste pole' })
    expect(input).not.toHaveAttribute('aria-invalid')
    expect(input).not.toHaveAttribute('aria-describedby')
    expect(input).not.toHaveAttribute('aria-required')
  })
})

describe('Tabs', () => {
  it('merges caller classes and keeps the list wrapping with coarse touch targets', async () => {
    const user = userEvent.setup()

    render(
      <Tabs defaultValue="one" className="custom-tabs">
        <TabsList variant="line" className="custom-list">
          <TabsTrigger value="one" className="custom-trigger">
            Pierwsza
          </TabsTrigger>
          <TabsTrigger value="two">Druga</TabsTrigger>
        </TabsList>
        <TabsContent value="one" className="custom-content">
          Treść pierwsza
        </TabsContent>
        <TabsContent value="two">Treść druga</TabsContent>
      </Tabs>,
    )

    const root = document.querySelector('[data-slot="tabs"]') as HTMLElement
    expect(root).toHaveClass('custom-tabs', 'group/tabs', 'flex', 'gap-2')
    expect(root).toHaveAttribute('data-orientation', 'horizontal')

    const list = screen.getByRole('tablist')
    expect(list).toHaveClass(
      'custom-list',
      'flex-wrap',
      'max-w-full',
      'pointer-coarse:min-h-11',
    )
    expect(list).toHaveAttribute('data-variant', 'line')

    const first = screen.getByRole('tab', { name: 'Pierwsza' })
    expect(first).toHaveClass(
      'custom-trigger',
      'inline-flex',
      'pointer-coarse:min-h-11',
      'pointer-coarse:min-w-11',
    )
    expect(screen.getByRole('tab', { name: 'Druga' })).toHaveClass(
      'pointer-coarse:min-h-11',
      'pointer-coarse:min-w-11',
    )

    const content = screen.getByRole('tabpanel', { name: 'Pierwsza' })
    expect(content).toHaveClass('custom-content', 'flex-1', 'text-sm')

    await user.click(screen.getByRole('tab', { name: 'Druga' }))
    expect(
      screen.getByRole('tabpanel', { name: 'Druga' }),
    ).toHaveTextContent('Treść druga')
  })
})

function ControlledCheckbox(props: { disabled?: boolean; invalid?: boolean }) {
  const [checked, setChecked] = useState(false)

  return (
    <Checkbox
      id="consent"
      label="Akceptuję regulamin"
      description="Wymagane do rejestracji"
      checked={checked}
      onCheckedChange={setChecked}
      {...props}
    />
  )
}

describe('Checkbox', () => {
  it('toggles with the keyboard and exposes label and description', async () => {
    const user = userEvent.setup()

    render(<ControlledCheckbox />)

    const checkbox = screen.getByRole('checkbox', {
      name: 'Akceptuję regulamin',
    })
    expect(screen.getByLabelText('Akceptuję regulamin')).toBe(checkbox)
    expect(checkbox).not.toBeChecked()
    expect(checkbox).toHaveAccessibleDescription('Wymagane do rejestracji')

    checkbox.focus()
    await user.keyboard(' ')
    expect(checkbox).toBeChecked()

    await user.keyboard(' ')
    expect(checkbox).not.toBeChecked()
  })

  it('toggles when the label or description is clicked', async () => {
    const user = userEvent.setup()

    render(<ControlledCheckbox />)

    const checkbox = screen.getByRole('checkbox', {
      name: 'Akceptuję regulamin',
    })

    await user.click(screen.getByText('Akceptuję regulamin'))
    expect(checkbox).toBeChecked()

    await user.click(screen.getByText('Wymagane do rejestracji'))
    expect(checkbox).not.toBeChecked()
  })

  it('respects disabled and invalid states', async () => {
    const user = userEvent.setup()
    const onCheckedChange = vi.fn()

    render(
      <Checkbox
        id="disabled"
        label="Zgoda"
        checked={false}
        onCheckedChange={onCheckedChange}
        disabled
        invalid
      />,
    )

    const checkbox = screen.getByRole('checkbox', { name: 'Zgoda' })
    expect(checkbox).toBeDisabled()
    expect(checkbox).toHaveAttribute('aria-invalid', 'true')

    await user.click(checkbox)
    expect(onCheckedChange).not.toHaveBeenCalled()
  })
})

describe('Card', () => {
  it('renders its sections and defaults CardTitle to a level-3 heading', () => {
    render(
      <Card>
        <CardHeader>
          <CardTitle>Tytuł karty</CardTitle>
        </CardHeader>
        <CardContent>Treść</CardContent>
        <CardFooter>Stopka</CardFooter>
      </Card>,
    )

    const heading = screen.getByRole('heading', {
      level: 3,
      name: 'Tytuł karty',
    })
    expect(heading.tagName).toBe('H3')
    expect(screen.getByText('Treść')).toBeInTheDocument()
    expect(screen.getByText('Stopka')).toBeInTheDocument()
  })

  it('allows choosing h2 and h4 for CardTitle', () => {
    render(
      <>
        <CardTitle as="h2">Tytuł sekcji</CardTitle>
        <CardTitle as="h4">Podtytuł</CardTitle>
      </>,
    )

    expect(
      screen.getByRole('heading', { level: 2, name: 'Tytuł sekcji' }),
    ).toBeInTheDocument()
    expect(
      screen.getByRole('heading', { level: 4, name: 'Podtytuł' }),
    ).toBeInTheDocument()
  })
})

describe('Badge', () => {
  it.each([
    'default',
    'secondary',
    'outline',
    'success',
    'warning',
    'info',
    'destructive',
  ] as const)('renders the %s tone with its visible label', (variant) => {
    render(<Badge variant={variant}>Status</Badge>)

    const badge = screen.getByText('Status')
    expect(badge).toBeVisible()
    expect(badge).toHaveAttribute('data-variant', variant)
  })

  it('supports asChild for link badges', () => {
    render(
      <Badge asChild variant="info">
        <a href="/details">Szczegóły</a>
      </Badge>,
    )

    const link = screen.getByRole('link', { name: 'Szczegóły' })
    expect(link).toHaveAttribute('href', '/details')
    expect(link).toHaveClass('pointer-coarse:min-h-11', 'pointer-coarse:min-w-11')
  })
})

describe('Skeleton', () => {
  it('renders a loading placeholder', () => {
    render(<Skeleton data-testid="skeleton" />)

    expect(screen.getByTestId('skeleton')).toHaveAttribute(
      'data-slot',
      'skeleton',
    )
  })
})

describe('shared coarse-pointer touch targets', () => {
  it('applies coarse-pointer min dimensions to interactive primitives', () => {
    render(
      <>
        <Button>Zapisz</Button>
        <Input aria-label="Nazwa" />
        <Checkbox
          id="touch"
          label="Zgoda"
          checked={false}
          onCheckedChange={() => {}}
        />
      </>,
    )

    for (const element of [
      screen.getByRole('button', { name: 'Zapisz' }),
      screen.getByRole('textbox', { name: 'Nazwa' }),
      screen.getByRole('checkbox', { name: 'Zgoda' }),
    ]) {
      expect(element).toHaveClass(
        'pointer-coarse:min-h-11',
        'pointer-coarse:min-w-11',
      )
      expect(element).not.toHaveClass('touch-target')
    }
  })

  it('keeps the input min-w-0 layout utility while coarse min-width wins', () => {
    render(<Input aria-label="Nazwa" />)

    const input = screen.getByRole('textbox', { name: 'Nazwa' })
    expect(input).toHaveClass(
      'min-w-0',
      'pointer-coarse:min-w-11',
      'pointer-coarse:min-h-11',
    )
  })
})
