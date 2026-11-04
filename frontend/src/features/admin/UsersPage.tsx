import { Search } from 'lucide-react'
import { useEffect, useMemo, useState } from 'react'

import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { formatCount } from '@/lib/format'
import type { UserSummary } from '@/types/api'

import {
  generatePassword,
  UserDialog,
  type UserDialogMode,
} from './UserDialog'
import { UserTable } from './UserTable'
import { useAdminUsers, type AdminUsersParams } from './useAdminUsers'

export const ADMIN_USERS_PAGE_SIZE = 20
export const ADMIN_USERS_SEARCH_DEBOUNCE_MS = 250

interface DialogState {
  mode: UserDialogMode
  user: UserSummary | null
  /** Prepared once when the reset dialog opens; cleared when it closes. */
  generatedPassword?: string
}

export function UsersPage() {
  const [search, setSearch] = useState('')
  const [debouncedSearch, setDebouncedSearch] = useState('')
  const [offset, setOffset] = useState(0)
  const [dialog, setDialog] = useState<DialogState | null>(null)

  useEffect(() => {
    if (search === debouncedSearch) {
      return
    }

    const timer = setTimeout(() => {
      setDebouncedSearch(search)
      setOffset(0)
    }, ADMIN_USERS_SEARCH_DEBOUNCE_MS)

    return () => clearTimeout(timer)
  }, [debouncedSearch, search])

  const query = debouncedSearch.trim()

  const params = useMemo<AdminUsersParams>(
    () => ({
      q: query || undefined,
      limit: ADMIN_USERS_PAGE_SIZE,
      offset,
    }),
    [offset, query],
  )

  const { data, isPending, isError, isFetching, refetch } =
    useAdminUsers(params)

  const users = data?.users ?? []
  const total = data?.total ?? 0
  const pageCount = Math.max(1, Math.ceil(total / ADMIN_USERS_PAGE_SIZE))
  const page = Math.floor(offset / ADMIN_USERS_PAGE_SIZE) + 1
  const canGoPrevious = offset > 0
  const canGoNext = offset + ADMIN_USERS_PAGE_SIZE < total

  function openCreate() {
    setDialog({ mode: 'create', user: null })
  }

  function openEdit(user: UserSummary) {
    setDialog({ mode: 'edit', user })
  }

  function openResetPassword(user: UserSummary) {
    setDialog({ mode: 'reset', user, generatedPassword: generatePassword() })
  }

  return (
    <section
      data-testid="admin-users-page"
      aria-labelledby="admin-users-title"
      className="flex h-full flex-col gap-4 overflow-y-auto p-6"
    >
      <div className="flex flex-wrap items-start justify-between gap-3">
        <div className="flex flex-col gap-1">
          <h2 id="admin-users-title" className="text-lg font-semibold">
            Użytkownicy
          </h2>
          <p className="text-sm text-muted-foreground">
            Twórz konta, zmieniaj role i resetuj hasła.
          </p>
        </div>
        <Button type="button" onClick={openCreate}>
          Nowy użytkownik
        </Button>
      </div>

      <div className="relative w-full max-w-sm">
        <Search
          aria-hidden="true"
          className="pointer-events-none absolute top-1/2 left-2 size-4 -translate-y-1/2 text-muted-foreground"
        />
        <Input
          type="search"
          aria-label="Szukaj użytkownika"
          placeholder="Szukaj po nazwie użytkownika"
          value={search}
          onChange={(event) => setSearch(event.target.value)}
          className="pl-8"
        />
      </div>

      {isError ? (
        <div
          role="alert"
          className="rounded-lg border border-destructive/40 p-3 text-sm text-destructive"
        >
          <p>Nie udało się pobrać listy użytkowników.</p>
          <button
            type="button"
            className="mt-2 min-h-8 underline underline-offset-4"
            onClick={() => void refetch()}
          >
            Spróbuj ponownie
          </button>
        </div>
      ) : null}

      {isPending ? (
        <p role="status" className="text-sm text-muted-foreground">
          Ładowanie użytkowników…
        </p>
      ) : null}

      {!isPending && !isError && users.length === 0 ? (
        <p role="status" className="text-sm text-muted-foreground">
          Brak użytkowników do wyświetlenia.
        </p>
      ) : null}

      {!isError && users.length > 0 ? (
        <div className="rounded-lg border border-border">
          <UserTable
            users={users}
            onEdit={openEdit}
            onResetPassword={openResetPassword}
          />
        </div>
      ) : null}

      <div className="flex flex-wrap items-center justify-between gap-3">
        <span className="text-xs text-muted-foreground">
          {isFetching ? 'Ładowanie…' : `Łącznie: ${formatCount(total)}`}
        </span>
        <div className="flex items-center gap-2">
          <Button
            type="button"
            variant="outline"
            size="sm"
            disabled={!canGoPrevious || isFetching}
            onClick={() =>
              setOffset(Math.max(0, offset - ADMIN_USERS_PAGE_SIZE))
            }
          >
            Poprzednia strona
          </Button>
          <span className="text-xs text-muted-foreground">
            Strona {page} z {pageCount}
          </span>
          <Button
            type="button"
            variant="outline"
            size="sm"
            disabled={!canGoNext || isFetching}
            onClick={() => setOffset(offset + ADMIN_USERS_PAGE_SIZE)}
          >
            Następna strona
          </Button>
        </div>
      </div>

      <UserDialog
        open={dialog !== null}
        mode={dialog?.mode ?? 'create'}
        user={dialog?.user ?? null}
        generatedPassword={dialog?.generatedPassword ?? ''}
        onOpenChange={(open) => {
          if (!open) {
            setDialog(null)
          }
        }}
      />
    </section>
  )
}
