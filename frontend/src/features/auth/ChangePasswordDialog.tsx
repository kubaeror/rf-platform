import { useEffect, useRef, useState } from 'react'
import type { FormEvent, ReactNode } from 'react'
import { Loader2 } from 'lucide-react'
import { toast } from 'sonner'

import { Button } from '@/components/ui/button'
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
  DialogTrigger,
} from '@/components/ui/dialog'
import { Field } from '@/components/ui/field'
import { Input } from '@/components/ui/input'
import { ApiError, apiFetch } from '@/lib/api'
import { apiErrorMessage } from '@/lib/apiErrors'

export interface ChangePasswordDialogProps {
  open?: boolean
  onOpenChange?: (open: boolean) => void
  trigger?: ReactNode
  onCloseAutoFocus?: (event: Event) => void
}

type PasswordField = 'current' | 'new' | 'confirm'
type PasswordFieldErrors = Partial<Record<PasswordField, string>>

const VALIDATION_MESSAGES = {
  currentRequired: 'Podaj obecne hasło.',
  newRequired: 'Podaj nowe hasło.',
  confirmRequired: 'Potwierdź nowe hasło.',
  mismatch: 'Nowe hasła nie są takie same',
} as const

const CURRENT_PASSWORD_ERROR = 'Obecne hasło jest nieprawidłowe'
const NEW_PASSWORD_ERROR = 'Nowe hasło nie spełnia wymagań'
const GENERIC_ERROR = 'Nie udało się zmienić hasła. Spróbuj ponownie.'

export function ChangePasswordDialog({
  open,
  onOpenChange,
  trigger,
  onCloseAutoFocus,
}: ChangePasswordDialogProps = {}) {
  const isControlled = open !== undefined
  const [internalOpen, setInternalOpen] = useState(false)
  const dialogOpen = isControlled ? open : internalOpen

  const [currentPassword, setCurrentPassword] = useState('')
  const [newPassword, setNewPassword] = useState('')
  const [confirmPassword, setConfirmPassword] = useState('')
  const [fieldErrors, setFieldErrors] = useState<PasswordFieldErrors>({})
  const [error, setError] = useState<string | null>(null)
  const [isSubmitting, setIsSubmitting] = useState(false)

  const currentRef = useRef<HTMLInputElement>(null)
  const newRef = useRef<HTMLInputElement>(null)
  const confirmRef = useRef<HTMLInputElement>(null)
  const pendingFocusRef = useRef<PasswordField | null>(null)

  // API errors arrive while the form is still disabled; focus the linked field
  // once submitting settles so the field is actually focusable.
  useEffect(() => {
    if (isSubmitting) {
      return
    }

    const field = pendingFocusRef.current
    if (!field) {
      return
    }

    pendingFocusRef.current = null
    if (field === 'current') {
      currentRef.current?.focus()
    } else if (field === 'new') {
      newRef.current?.focus()
    } else {
      confirmRef.current?.focus()
    }
  }, [isSubmitting])

  function resetFields() {
    pendingFocusRef.current = null
    setCurrentPassword('')
    setNewPassword('')
    setConfirmPassword('')
    setFieldErrors({})
    setError(null)
    setIsSubmitting(false)
  }

  function handleOpenChange(nextOpen: boolean) {
    if (!isControlled) {
      setInternalOpen(nextOpen)
    }
    onOpenChange?.(nextOpen)

    if (!nextOpen) {
      resetFields()
    }
  }

  function clearFieldError(field: PasswordField) {
    setError(null)
    setFieldErrors((previous) => {
      if (!previous[field]) {
        return previous
      }

      const next = { ...previous }
      delete next[field]
      return next
    })
  }

  function focusField(field: PasswordField) {
    const refs: Record<PasswordField, typeof currentRef> = {
      current: currentRef,
      new: newRef,
      confirm: confirmRef,
    }
    refs[field].current?.focus()
  }

  function showApiError(caught: unknown) {
    if (caught instanceof ApiError) {
      if (caught.status === 422) {
        setFieldErrors({ current: CURRENT_PASSWORD_ERROR })
        pendingFocusRef.current = 'current'
        return
      }

      if (caught.status === 400) {
        setFieldErrors({ new: NEW_PASSWORD_ERROR })
        pendingFocusRef.current = 'new'
        return
      }
    }

    setError(apiErrorMessage(caught, GENERIC_ERROR))
  }

  async function handleSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()
    setError(null)

    const errors: PasswordFieldErrors = {}

    if (!currentPassword) {
      errors.current = VALIDATION_MESSAGES.currentRequired
    }
    if (!newPassword) {
      errors.new = VALIDATION_MESSAGES.newRequired
    }
    if (!confirmPassword) {
      errors.confirm = VALIDATION_MESSAGES.confirmRequired
    }

    if (errors.current || errors.new || errors.confirm) {
      setFieldErrors(errors)
      if (errors.current) {
        focusField('current')
      } else if (errors.new) {
        focusField('new')
      } else {
        focusField('confirm')
      }
      return
    }

    if (newPassword !== confirmPassword) {
      setFieldErrors({ confirm: VALIDATION_MESSAGES.mismatch })
      focusField('confirm')
      return
    }

    setFieldErrors({})
    setIsSubmitting(true)

    try {
      await apiFetch<void>('/api/v1/auth/change-password', {
        method: 'POST',
        body: {
          current_password: currentPassword,
          new_password: newPassword,
        },
      })
      toast.success('Hasło zostało zmienione')
      handleOpenChange(false)
    } catch (caught) {
      showApiError(caught)
    } finally {
      setIsSubmitting(false)
    }
  }

  return (
    <Dialog open={dialogOpen} onOpenChange={handleOpenChange}>
      {trigger ? (
        <DialogTrigger asChild>{trigger}</DialogTrigger>
      ) : isControlled ? null : (
        <DialogTrigger asChild>
          <Button variant="outline">Zmień hasło</Button>
        </DialogTrigger>
      )}

      <DialogContent onCloseAutoFocus={onCloseAutoFocus}>
        <DialogHeader>
          <DialogTitle>Zmiana hasła</DialogTitle>
          <DialogDescription>
            Zmiana hasła nie kończy bieżącej sesji.
          </DialogDescription>
        </DialogHeader>

        <form
          className="flex min-w-0 flex-col gap-3"
          noValidate
          onSubmit={handleSubmit}
        >
          <Field
            id="change-current-password"
            label="Obecne hasło"
            error={fieldErrors.current}
          >
            {({ id, ...controlProps }) => (
              <Input
                ref={currentRef}
                {...controlProps}
                id={id}
                name="current-password"
                type="password"
                autoComplete="current-password"
                value={currentPassword}
                onChange={(event) => {
                  setCurrentPassword(event.target.value)
                  clearFieldError('current')
                }}
                disabled={isSubmitting}
                required
              />
            )}
          </Field>

          <Field
            id="change-new-password"
            label="Nowe hasło"
            error={fieldErrors.new}
          >
            {({ id, ...controlProps }) => (
              <Input
                ref={newRef}
                {...controlProps}
                id={id}
                name="new-password"
                type="password"
                autoComplete="new-password"
                value={newPassword}
                onChange={(event) => {
                  setNewPassword(event.target.value)
                  clearFieldError('new')
                }}
                disabled={isSubmitting}
                required
              />
            )}
          </Field>

          <Field
            id="change-confirm-password"
            label="Potwierdź nowe hasło"
            error={fieldErrors.confirm}
          >
            {({ id, ...controlProps }) => (
              <Input
                ref={confirmRef}
                {...controlProps}
                id={id}
                name="confirm-password"
                type="password"
                autoComplete="new-password"
                value={confirmPassword}
                onChange={(event) => {
                  setConfirmPassword(event.target.value)
                  clearFieldError('confirm')
                }}
                disabled={isSubmitting}
                required
              />
            )}
          </Field>

          {error ? (
            <p
              role="alert"
              className="rounded-lg border border-destructive/40 bg-destructive/10 px-3 py-2 text-sm break-words text-destructive"
            >
              {error}
            </p>
          ) : null}

          <DialogFooter>
            <Button type="submit" disabled={isSubmitting}>
              {isSubmitting ? (
                <>
                  <Loader2 aria-hidden="true" className="animate-spin" />
                  Zapisywanie…
                </>
              ) : (
                'Zapisz nowe hasło'
              )}
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  )
}
