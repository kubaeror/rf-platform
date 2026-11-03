import { useEffect, useRef, useState } from 'react'
import type { FormEvent } from 'react'
import { Copy } from 'lucide-react'
import { toast } from 'sonner'

import { Button } from '@/components/ui/button'
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from '@/components/ui/dialog'
import { Input } from '@/components/ui/input'
import { Label } from '@/components/ui/label'
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from '@/components/ui/select'
import { ApiError } from '@/lib/api'
import type { Role, UserSummary } from '@/types/api'

import {
  roleLabel,
  useCreateUser,
  useUpdateUser,
} from './useAdminUsers'

export type UserDialogMode = 'create' | 'edit' | 'reset'

const ROLES: Role[] = ['admin', 'user']

const PASSWORD_BYTES = 24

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

function errorMessage(error: unknown, fallback: string): string {
  return error instanceof ApiError ? error.message : fallback
}

export interface UserDialogProps {
  open: boolean
  mode: UserDialogMode
  user?: UserSummary | null
  onOpenChange: (open: boolean) => void
}

export function UserDialog({
  open,
  mode,
  user,
  onOpenChange,
}: UserDialogProps) {
  const createUser = useCreateUser()
  const updateUser = useUpdateUser()

  const [username, setUsername] = useState('')
  const [password, setPassword] = useState('')
  const [role, setRole] = useState<Role>('user')
  const [active, setActive] = useState(true)
  const [generatedPassword, setGeneratedPassword] = useState('')
  const [confirming, setConfirming] = useState(false)
  const [error, setError] = useState<string | null>(null)
  const cancelDeactivateRef = useRef<HTMLButtonElement>(null)

  useEffect(() => {
    if (confirming) {
      cancelDeactivateRef.current?.focus()
    }
  }, [confirming])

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
    setConfirming(false)

    if (!open) {
      setGeneratedPassword('')
    } else if (mode === 'create') {
      setUsername('')
      setPassword('')
      setRole('user')
    } else if (mode === 'edit' && user) {
      setRole(user.role)
      setActive(user.is_active)
    } else if (mode === 'reset' && user) {
      setGeneratedPassword(generatePassword())
    }
  }

  async function submitCreate(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()
    setError(null)

    const trimmedUsername = username.trim()
    if (!trimmedUsername || !password) {
      setError('Nazwa użytkownika i hasło są wymagane.')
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
      setError(errorMessage(submitError, 'Nie udało się utworzyć użytkownika.'))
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
      onOpenChange(false)
    } catch (submitError) {
      setConfirming(false)
      setError(errorMessage(submitError, 'Nie udało się zapisać zmian.'))
    }
  }

  function submitEdit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()

    if (user?.is_active && !active) {
      setConfirming(true)
      return
    }

    void submitUpdate()
  }

  async function submitReset() {
    if (!user || !generatedPassword) {
      return
    }

    setError(null)

    try {
      await updateUser.mutateAsync({
        id: user.id,
        input: { password: generatedPassword },
      })
      toast.success('Hasło zostało zresetowane.')
      setGeneratedPassword('')
      onOpenChange(false)
    } catch (submitError) {
      setError(errorMessage(submitError, 'Nie udało się zresetować hasła.'))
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

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent>
        <DialogHeader>
          <DialogTitle>{title}</DialogTitle>
          <DialogDescription>
            {mode === 'create'
              ? 'Utwórz konto i przypisz mu rolę.'
              : mode === 'edit' && user
                ? `Konto ${user.username}.`
                : mode === 'reset' && user
                  ? `Konto ${user.username}. Wygeneruj nowe hasło i przekaż je użytkownikowi.`
                  : 'Wygeneruj nowe hasło i przekaż je użytkownikowi.'}
          </DialogDescription>
        </DialogHeader>

        {error ? (
          <p
            role="alert"
            className="rounded-lg border border-destructive/40 p-2 text-sm text-destructive"
          >
            {error}
          </p>
        ) : null}

        {mode === 'create' ? (
          <form className="flex flex-col gap-3" onSubmit={submitCreate}>
            <div className="flex flex-col gap-1.5">
              <Label htmlFor="user-username">Nazwa użytkownika</Label>
              <Input
                id="user-username"
                autoComplete="off"
                value={username}
                onChange={(event) => setUsername(event.target.value)}
              />
            </div>

            <div className="flex flex-col gap-1.5">
              <Label htmlFor="user-password">Hasło</Label>
              <Input
                id="user-password"
                type="password"
                autoComplete="new-password"
                value={password}
                onChange={(event) => setPassword(event.target.value)}
              />
            </div>

            <div className="flex flex-col gap-1.5">
              <Label id="user-role-label">Rola</Label>
              <Select
                value={role}
                onValueChange={(value) => setRole(value as Role)}
              >
                <SelectTrigger
                  aria-labelledby="user-role-label"
                  className="w-full"
                >
                  <SelectValue />
                </SelectTrigger>
                <SelectContent>
                  {ROLES.map((option) => (
                    <SelectItem key={option} value={option}>
                      {roleLabel(option)}
                    </SelectItem>
                  ))}
                </SelectContent>
              </Select>
            </div>

            <DialogFooter>
              <Button
                type="button"
                variant="outline"
                onClick={() => onOpenChange(false)}
              >
                Anuluj
              </Button>
              <Button type="submit" disabled={createUser.isPending}>
                Utwórz użytkownika
              </Button>
            </DialogFooter>
          </form>
        ) : null}

        {mode === 'edit' && user ? (
          confirming ? (
            <div
              role="alertdialog"
              aria-modal="true"
              aria-labelledby="deactivate-confirm-title"
              aria-describedby="deactivate-confirm-description"
              className="flex flex-col gap-3"
            >
              <h3
                id="deactivate-confirm-title"
                className="text-sm font-medium"
              >
                Potwierdź dezaktywację
              </h3>
              <p
                id="deactivate-confirm-description"
                className="text-sm"
              >
                Czy na pewno zdezaktywować konto {user.username}? Użytkownik
                natychmiast straci dostęp.
              </p>
              <DialogFooter>
                <Button
                  ref={cancelDeactivateRef}
                  type="button"
                  variant="outline"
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
            </div>
          ) : (
            <form className="flex flex-col gap-3" onSubmit={submitEdit}>
              <div className="flex flex-col gap-1.5">
                <Label id="user-role-label">Rola</Label>
                <Select
                  value={role}
                  onValueChange={(value) => setRole(value as Role)}
                >
                  <SelectTrigger
                    aria-labelledby="user-role-label"
                    className="w-full"
                  >
                    <SelectValue />
                  </SelectTrigger>
                  <SelectContent>
                    {ROLES.map((option) => (
                      <SelectItem key={option} value={option}>
                        {roleLabel(option)}
                      </SelectItem>
                    ))}
                  </SelectContent>
                </Select>
              </div>

              <div className="flex items-center gap-2">
                <input
                  id="user-active"
                  type="checkbox"
                  className="size-4 rounded border-input accent-primary"
                  checked={active}
                  onChange={(event) => setActive(event.target.checked)}
                />
                <Label htmlFor="user-active">Konto aktywne</Label>
              </div>

              <DialogFooter>
                <Button
                  type="button"
                  variant="outline"
                  onClick={() => onOpenChange(false)}
                >
                  Anuluj
                </Button>
                <Button type="submit" disabled={updateUser.isPending}>
                  Zapisz zmiany
                </Button>
              </DialogFooter>
            </form>
          )
        ) : null}

        {mode === 'reset' ? (
          <div className="flex flex-col gap-3">
            <div className="flex flex-col gap-1.5">
              <Label htmlFor="reset-password">Nowe hasło</Label>
              <div className="flex gap-2">
                <Input
                  id="reset-password"
                  readOnly
                  value={generatedPassword}
                  className="font-mono"
                />
                <Button
                  type="button"
                  variant="outline"
                  disabled={!generatedPassword}
                  onClick={() => void copyPassword()}
                >
                  <Copy aria-hidden="true" />
                  Kopiuj hasło
                </Button>
              </div>
            </div>

            <p className="text-xs text-muted-foreground">
              Hasło zostanie wyświetlone tylko raz. Skopiuj je teraz i przekaż
              użytkownikowi.
            </p>

            <DialogFooter>
              <Button
                type="button"
                variant="outline"
                onClick={() => onOpenChange(false)}
              >
                Anuluj
              </Button>
              <Button
                type="button"
                disabled={updateUser.isPending || !generatedPassword}
                onClick={() => void submitReset()}
              >
                Zresetuj hasło
              </Button>
            </DialogFooter>
          </div>
        ) : null}
      </DialogContent>
    </Dialog>
  )
}
