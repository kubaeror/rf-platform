import { useEffect, useLayoutEffect, useRef, useState } from 'react'
import type { FormEvent } from 'react'
import { Copy } from 'lucide-react'
import { toast } from 'sonner'

import { Button } from '@/components/ui/button'
import { Checkbox } from '@/components/ui/checkbox'
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from '@/components/ui/dialog'
import { Field } from '@/components/ui/field'
import { Input } from '@/components/ui/input'
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from '@/components/ui/select'
import { apiErrorMessage } from '@/lib/apiErrors'
import { isKnownLabel } from '@/lib/labels'
import type { Role, UserSummary } from '@/types/api'

import {
  roleLabel,
  useCreateUser,
  useUpdateUser,
} from './useAdminUsers'

export type UserDialogMode = 'create' | 'edit' | 'reset'

const ROLES: Role[] = ['admin', 'user']

const PASSWORD_BYTES = 24

export const USER_DIALOG_VALIDATION_MESSAGES = {
  usernameRequired: 'Nazwa użytkownika jest wymagana.',
  passwordRequired: 'Hasło jest wymagane.',
} as const

/**
 * Generate a hex password from `byteLength` cryptographically random bytes.
 * The default 24 bytes render as 48 hex characters.
 */
export function generatePassword(byteLength = PASSWORD_BYTES): string {
  const bytes = new Uint8Array(byteLength)
  crypto.getRandomValues(bytes)

  return Array.from(bytes, (byte) => byte.toString(16).padStart(2, '0')).join(
    '',
  )
}

type UserField = 'username' | 'password' | 'resetPassword'
type UserFieldErrors = Partial<Record<UserField, string>>

const FOCUSABLE_CONTROL_SELECTOR =
  'a[href], button, input:not([type="hidden"]), select, textarea, summary, [role="button"], [role="link"], [contenteditable="true"]'

function getMeaningfulFocusTarget(element: Element | null): HTMLElement | null {
  if (
    typeof document === 'undefined' ||
    !(element instanceof HTMLElement) ||
    !element.isConnected ||
    element === document.body ||
    element === document.documentElement ||
    element.matches(':disabled') ||
    element.closest('[inert]')
  ) {
    return null
  }

  return element
}

function focusIfMeaningful(element: HTMLElement | null): boolean {
  const target = getMeaningfulFocusTarget(element)
  if (!target) {
    return false
  }

  try {
    target.focus({ preventScroll: true })
  } catch {
    try {
      target.focus()
    } catch {
      return false
    }
  }

  return document.activeElement === target
}

type TemporaryTabIndexCleanup = () => void

/**
 * Focus a landmark that is not normally tabbable by lending it a temporary
 * `tabindex="-1"` and restoring the original attribute when focus leaves. The
 * cleanup is also handed back so callers can remove the attribute if the
 * dialog unmounts while the landmark still has focus.
 */
function focusWithTemporaryTabIndex(
  element: HTMLElement | null,
  onTemporaryFocus?: (cleanup: TemporaryTabIndexCleanup) => void,
): boolean {
  const target = getMeaningfulFocusTarget(element)
  if (!target) {
    return false
  }

  if (focusIfMeaningful(target) || target.hasAttribute('tabindex')) {
    return document.activeElement === target
  }

  target.setAttribute('tabindex', '-1')
  if (!focusIfMeaningful(target)) {
    target.removeAttribute('tabindex')
    return false
  }

  let active = true
  const restore = () => {
    if (!active) {
      return
    }

    active = false
    target.removeAttribute('tabindex')
    target.removeEventListener('blur', restore)
  }
  target.addEventListener('blur', restore, { once: true })
  onTemporaryFocus?.(restore)
  return true
}

function focusFirstInteractive(root: ParentNode, dialog: Element | null): boolean {
  for (const candidate of root.querySelectorAll<HTMLElement>(
    FOCUSABLE_CONTROL_SELECTOR,
  )) {
    if (dialog?.contains(candidate)) {
      continue
    }
    if (candidate.closest('[hidden], [inert]')) {
      continue
    }
    if (focusIfMeaningful(candidate)) {
      return true
    }
  }

  return false
}

/**
 * Controlled dialogs without a trigger/return target must still restore focus
 * somewhere sensible on close. Prefer a page control, then the main landmark
 * (lent `tabindex="-1"` when needed), and never intentionally land on `<body>`
 * when the component owns a persistent fallback anchor.
 */
function focusStandaloneFallback(
  dialog: Element | null,
  onTemporaryFocus?: (cleanup: TemporaryTabIndexCleanup) => void,
): boolean {
  if (typeof document === 'undefined') {
    return false
  }

  const main = document.querySelector<HTMLElement>('main, [role="main"]')
  if (main && !dialog?.contains(main)) {
    if (focusFirstInteractive(main, dialog)) {
      return true
    }
    if (focusWithTemporaryTabIndex(main, onTemporaryFocus)) {
      return true
    }
  }

  if (focusFirstInteractive(document, dialog)) {
    return true
  }

  return false
}

export interface UserDialogProps {
  open: boolean
  mode: UserDialogMode
  user?: UserSummary | null
  /**
   * Password prepared by the caller when it opens the reset dialog. Generating
   * it in the open handler keeps `crypto.getRandomValues` out of render.
   */
  generatedPassword?: string
  /** Trigger to restore focus to when the opener itself is unavailable. */
  returnFocusTo?: HTMLElement | null
  onOpenChange: (open: boolean) => void
}

export function UserDialog({
  open,
  mode,
  user,
  generatedPassword = '',
  returnFocusTo = null,
  onOpenChange,
}: UserDialogProps) {
  const createUser = useCreateUser()
  const updateUser = useUpdateUser()

  const [username, setUsername] = useState('')
  const [password, setPassword] = useState('')
  const [role, setRole] = useState<Role>('user')
  const [active, setActive] = useState(true)
  const [confirming, setConfirming] = useState(false)
  const [error, setError] = useState<string | null>(null)
  const [fieldErrors, setFieldErrors] = useState<UserFieldErrors>({})

  const usernameRef = useRef<HTMLInputElement>(null)
  const passwordRef = useRef<HTMLInputElement>(null)
  const resetInputRef = useRef<HTMLInputElement>(null)
  const submitEditRef = useRef<HTMLButtonElement>(null)
  const cancelDeactivateRef = useRef<HTMLButtonElement>(null)
  const returnFocusRef = useRef<HTMLElement | null>(null)
  const openerRef = useRef<HTMLElement | null>(null)
  const triggerFallbackRef = useRef<HTMLElement | null>(null)
  const standaloneFallbackRef = useRef<HTMLSpanElement>(null)
  const wasOpenRef = useRef(false)
  const wasConfirmingRef = useRef(false)
  const errorRef = useRef<HTMLParagraphElement>(null)
  const temporaryTabIndexCleanupRef = useRef<TemporaryTabIndexCleanup | null>(
    null,
  )

  const [previousSync, setPreviousSync] = useState<{
    mode: UserDialogMode
    open: boolean
    user: UserSummary | null | undefined
  } | null>(null)

  // Reset the form when the dialog opens for a different record. Adjusting
  // during render avoids a frame that shows the previous record's values.
  if (
    !previousSync ||
    previousSync.mode !== mode ||
    previousSync.open !== open ||
    previousSync.user !== user
  ) {
    setPreviousSync({ mode, open, user })
    setError(null)
    setFieldErrors({})
    setConfirming(false)

    if (open && mode === 'create') {
      setUsername('')
      setPassword('')
      setRole('user')
    } else if (open && mode === 'edit' && user) {
      setRole(user.role)
      setActive(user.is_active)
    }
  }

  useLayoutEffect(() => {
    if (open && !wasOpenRef.current) {
      openerRef.current = getMeaningfulFocusTarget(document.activeElement)
      triggerFallbackRef.current = getMeaningfulFocusTarget(returnFocusTo)
    } else if (open && returnFocusTo) {
      triggerFallbackRef.current = getMeaningfulFocusTarget(returnFocusTo)
    }

    wasOpenRef.current = open
  }, [open, returnFocusTo])

  useEffect(() => {
    if (confirming) {
      wasConfirmingRef.current = true
      cancelDeactivateRef.current?.focus()
      return
    }

    const wasConfirming = wasConfirmingRef.current
    wasConfirmingRef.current = false

    if (!open) {
      returnFocusRef.current = null
      return
    }

    if (wasConfirming) {
      const previous = returnFocusRef.current
      if (!focusIfMeaningful(previous)) {
        focusIfMeaningful(submitEditRef.current)
      }
      returnFocusRef.current = null
    }
  }, [confirming, open])

  useEffect(() => {
    if (!error) {
      return
    }

    errorRef.current?.focus()
    errorRef.current?.scrollIntoView?.({ block: 'center' })
  }, [error])

  useEffect(
    () => () => {
      temporaryTabIndexCleanupRef.current?.()
      temporaryTabIndexCleanupRef.current = null
    },
    [],
  )

  function registerTemporaryTabIndexCleanup(
    cleanup: TemporaryTabIndexCleanup,
  ) {
    temporaryTabIndexCleanupRef.current?.()
    temporaryTabIndexCleanupRef.current = cleanup
  }

  function handleDialogCloseAutoFocus(event: Event) {
    const dialogContent =
      event.currentTarget instanceof Element
        ? event.currentTarget
        : document.querySelector('[role="dialog"]')
    const focusOutsideClosingDialog = (element: Element | null) => {
      if (!(element instanceof HTMLElement)) {
        return false
      }
      if (dialogContent?.contains(element)) {
        return false
      }
      return focusIfMeaningful(element)
    }

    const focused =
      focusOutsideClosingDialog(openerRef.current) ||
      focusOutsideClosingDialog(triggerFallbackRef.current) ||
      focusStandaloneFallback(
        dialogContent,
        registerTemporaryTabIndexCleanup,
      ) ||
      focusIfMeaningful(standaloneFallbackRef.current)

    if (focused) {
      event.preventDefault()
    }
  }

  function clearFieldError(field: UserField) {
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

  function handleDialogOpenChange(nextOpen: boolean) {
    if (!nextOpen && confirming) {
      setConfirming(false)
      return
    }

    onOpenChange(nextOpen)
  }

  async function submitCreate(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()
    setError(null)
    setFieldErrors({})

    const trimmedUsername = username.trim()
    const errors: UserFieldErrors = {}

    if (!trimmedUsername) {
      errors.username = USER_DIALOG_VALIDATION_MESSAGES.usernameRequired
    }
    if (!password) {
      errors.password = USER_DIALOG_VALIDATION_MESSAGES.passwordRequired
    }

    if (errors.username || errors.password) {
      setFieldErrors(errors)
      if (errors.username) {
        usernameRef.current?.focus()
        usernameRef.current?.scrollIntoView?.({ block: 'center' })
      } else {
        passwordRef.current?.focus()
        passwordRef.current?.scrollIntoView?.({ block: 'center' })
      }
      return
    }

    try {
      await createUser.mutateAsync({
        username: trimmedUsername,
        password,
        role,
      })
      toast.success('Użytkownik został utworzony.')
      onOpenChange(false)
    } catch (submitError) {
      setError(
        apiErrorMessage(
          submitError,
          'Nie udało się utworzyć użytkownika.',
        ),
      )
    }
  }

  async function submitUpdate() {
    if (!user) {
      return
    }

    setError(null)

    try {
      await updateUser.mutateAsync({
        id: user.id,
        input: { role, is_active: active },
      })
      toast.success('Zmiany zostały zapisane.')
      setConfirming(false)
      onOpenChange(false)
    } catch (submitError) {
      setConfirming(false)
      setError(
        apiErrorMessage(submitError, 'Nie udało się zapisać zmian.'),
      )
    }
  }

  function submitEdit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()
    setError(null)
    setFieldErrors({})

    if (user?.is_active && !active) {
      returnFocusRef.current =
        getMeaningfulFocusTarget(document.activeElement) ??
        submitEditRef.current
      setConfirming(true)
      return
    }

    void submitUpdate()
  }

  async function submitReset(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()

    if (!user || !generatedPassword) {
      return
    }

    setError(null)
    setFieldErrors({})

    try {
      await updateUser.mutateAsync({
        id: user.id,
        input: { password: generatedPassword },
      })
      toast.success('Hasło zostało zresetowane.')
      onOpenChange(false)
    } catch (submitError) {
      setFieldErrors({
        resetPassword: apiErrorMessage(
          submitError,
          'Nie udało się zresetować hasła.',
        ),
      })
      resetInputRef.current?.focus()
    }
  }

  async function copyPassword() {
    try {
      await navigator.clipboard.writeText(generatedPassword)
      toast.success('Hasło skopiowane do schowka.')
    } catch {
      toast.error('Nie udało się skopiować hasła.')
    }
  }

  const title =
    mode === 'create'
      ? 'Nowy użytkownik'
      : mode === 'edit'
        ? 'Edytuj użytkownika'
        : 'Resetuj hasło'

  const description =
    mode === 'create'
      ? 'Utwórz konto i przypisz mu rolę.'
      : mode === 'edit' && user
        ? `Konto ${user.username}.`
        : mode === 'reset' && user
          ? `Konto ${user.username}. Wygeneruj nowe hasło i przekaż je użytkownikowi.`
          : 'Wygeneruj nowe hasło i przekaż je użytkownikowi.'

  const showingDeactivateConfirm =
    confirming && mode === 'edit' && user !== null && user !== undefined
  const roleOptions: Role[] = isKnownLabel('userRole', role)
    ? ROLES
    : [role, ...ROLES.filter((option) => option !== role)]

  function renderRoleOptions() {
    return roleOptions.map((option) => (
      <SelectItem key={option} value={option}>
        {isKnownLabel('userRole', option) ? (
          roleLabel(option)
        ) : (
          <span className="inline-flex min-w-0 flex-wrap items-center gap-1">
            <span>{roleLabel(option)}</span>
            <span className="text-xs text-muted-foreground">{option}</span>
          </span>
        )}
      </SelectItem>
    ))
  }

  return (
    <>
      <Dialog open={open} onOpenChange={handleDialogOpenChange}>
        <DialogContent
          aria-modal="true"
          onCloseAutoFocus={handleDialogCloseAutoFocus}
        >
          {showingDeactivateConfirm ? (
            <>
              <DialogHeader>
                <DialogTitle>Potwierdź dezaktywację</DialogTitle>
                <DialogDescription>
                  Czy na pewno zdezaktywować konto {user.username}? Użytkownik
                  natychmiast straci dostęp.
                </DialogDescription>
              </DialogHeader>

              <DialogFooter>
                <Button
                  ref={cancelDeactivateRef}
                  type="button"
                  variant="outline"
                  disabled={updateUser.isPending}
                  onClick={() => setConfirming(false)}
                >
                  Anuluj
                </Button>
                <Button
                  type="button"
                  variant="destructive"
                  disabled={updateUser.isPending}
                  onClick={() => void submitUpdate()}
                >
                  Dezaktywuj
                </Button>
              </DialogFooter>
            </>
          ) : (
            <>
              <DialogHeader>
                <DialogTitle>{title}</DialogTitle>
                <DialogDescription>{description}</DialogDescription>
              </DialogHeader>

              {error ? (
                <p
                  ref={errorRef}
                  tabIndex={-1}
                  role="alert"
                  className="rounded-lg border border-destructive/40 bg-destructive/10 p-2 text-sm break-words text-destructive outline-none focus-visible:ring-3 focus-visible:ring-ring/50"
                >
                  {error}
                </p>
              ) : null}

              {mode === 'create' ? (
                <form
                  className="flex min-w-0 flex-col gap-3"
                  noValidate
                  onSubmit={submitCreate}
                >
                  <Field
                    id="user-username"
                    label="Nazwa użytkownika"
                    error={fieldErrors.username}
                    required
                  >
                    {({ id, ...controlProps }) => (
                      <Input
                        ref={usernameRef}
                        {...controlProps}
                        id={id}
                        autoComplete="off"
                        value={username}
                        onChange={(event) => {
                          setUsername(event.target.value)
                          clearFieldError('username')
                        }}
                        disabled={createUser.isPending}
                      />
                    )}
                  </Field>

                  <Field
                    id="user-password"
                    label="Hasło"
                    error={fieldErrors.password}
                    required
                  >
                    {({ id, ...controlProps }) => (
                      <Input
                        ref={passwordRef}
                        {...controlProps}
                        id={id}
                        type="password"
                        autoComplete="new-password"
                        value={password}
                        onChange={(event) => {
                          setPassword(event.target.value)
                          clearFieldError('password')
                        }}
                        disabled={createUser.isPending}
                      />
                    )}
                  </Field>

                  <Field id="user-role" label="Rola">
                    {({ id, ...controlProps }) => (
                      <Select
                        value={role}
                        onValueChange={(value) => setRole(value as Role)}
                      >
                        <SelectTrigger
                          id={id}
                          {...controlProps}
                          aria-label="Rola"
                          className="w-full min-w-0"
                        >
                          <SelectValue />
                        </SelectTrigger>
                        <SelectContent>
                          {renderRoleOptions()}
                        </SelectContent>
                      </Select>
                    )}
                  </Field>

                  <DialogFooter>
                    <Button
                      type="button"
                      variant="outline"
                      onClick={() => onOpenChange(false)}
                    >
                      Anuluj
                    </Button>
                    <Button
                      type="submit"
                      disabled={createUser.isPending}
                    >
                      Utwórz użytkownika
                    </Button>
                  </DialogFooter>
                </form>
              ) : null}

              {mode === 'edit' && user ? (
                <form
                  className="flex min-w-0 flex-col gap-3"
                  onSubmit={submitEdit}
                >
                  <Field id="user-role" label="Rola">
                    {({ id, ...controlProps }) => (
                      <Select
                        value={role}
                        onValueChange={(value) => setRole(value as Role)}
                      >
                        <SelectTrigger
                          id={id}
                          {...controlProps}
                          aria-label="Rola"
                          className="w-full min-w-0"
                        >
                          <SelectValue />
                        </SelectTrigger>
                        <SelectContent>
                          {renderRoleOptions()}
                        </SelectContent>
                      </Select>
                    )}
                  </Field>

                  <Checkbox
                    id="user-active"
                    label="Konto aktywne"
                    checked={active}
                    onCheckedChange={setActive}
                  />

                  <DialogFooter>
                    <Button
                      type="button"
                      variant="outline"
                      onClick={() => onOpenChange(false)}
                    >
                      Anuluj
                    </Button>
                    <Button
                      ref={submitEditRef}
                      type="submit"
                      disabled={updateUser.isPending}
                    >
                      Zapisz zmiany
                    </Button>
                  </DialogFooter>
                </form>
              ) : null}

              {mode === 'reset' ? (
                <form
                  className="flex min-w-0 flex-col gap-3"
                  noValidate
                  onSubmit={submitReset}
                >
                  <Field
                    id="reset-password"
                    label="Nowe hasło"
                    error={fieldErrors.resetPassword}
                  >
                    {({ id, ...controlProps }) => (
                      <>
                        <div className="flex min-w-0 gap-2">
                          <Input
                            ref={resetInputRef}
                            {...controlProps}
                            id={id}
                            readOnly
                            value={generatedPassword}
                            className="min-w-0 flex-1 font-mono"
                          />
                          <Button
                            type="button"
                            variant="outline"
                            className="shrink-0"
                            disabled={
                              !generatedPassword || updateUser.isPending
                            }
                            onClick={() => void copyPassword()}
                          >
                            <Copy aria-hidden="true" />
                            Kopiuj hasło
                          </Button>
                        </div>
                        <p className="text-xs text-muted-foreground">
                          Hasło zostanie wyświetlone tylko raz. Skopiuj je teraz
                          i przekaż użytkownikowi.
                        </p>
                      </>
                    )}
                  </Field>

                  <DialogFooter>
                    <Button
                      type="button"
                      variant="outline"
                      disabled={updateUser.isPending}
                      onClick={() => onOpenChange(false)}
                    >
                      Anuluj
                    </Button>
                    <Button
                      type="submit"
                      disabled={updateUser.isPending || !generatedPassword}
                    >
                      Zresetuj hasło
                    </Button>
                  </DialogFooter>
                </form>
              ) : null}
            </>
          )}
        </DialogContent>
      </Dialog>
      <span
        ref={standaloneFallbackRef}
        tabIndex={-1}
        data-slot="user-dialog-focus-fallback"
        className="sr-only"
      />
    </>
  )
}
