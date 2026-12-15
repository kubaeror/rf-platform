import { useCallback, useEffect, useMemo, useRef, useState } from 'react'
import { useLocation, useNavigate } from 'react-router-dom'

import { EmptyState } from '@/components/data/empty-state'
import { FilterBar } from '@/components/data/filter-bar'
import { LoadingState } from '@/components/data/loading-state'
import { Pagination } from '@/components/data/pagination'
import { QueryState } from '@/components/data/query-state'
import { SearchField } from '@/components/data/search-field'
import { PageHeader } from '@/components/layout/page-header'
import { Button } from '@/components/ui/button'
import { useDebouncedValue } from '@/lib/useDebouncedValue'
import type { UserSummary } from '@/types/api'

import { useOutOfRangePageRecovery } from './adminUrlState'
import {
  generatePassword,
  UserDialog,
  type UserDialogMode,
} from './UserDialog'
import { UserTable } from './UserTable'
import { useAdminUsers, type AdminUsersParams } from './useAdminUsers'

export const ADMIN_USERS_PAGE_SIZE = 20
export const ADMIN_USERS_SEARCH_DEBOUNCE_MS = 250
export const ADMIN_USERS_SEARCH_PARAM_KEYS = ['q', 'page'] as const

export interface AdminUsersSearch {
  q: string
  /** 1-based page number; API offset is `(page - 1) * limit`. */
  page: number
}

export interface ParsedAdminUsersSearch {
  value: AdminUsersSearch
  invalidKeys: string[]
}

export function emptyAdminUsersSearch(): AdminUsersSearch {
  return { q: '', page: 1 }
}

function normalizeSearch(search: string): string {
  return search.startsWith('?') ? search.slice(1) : search
}

/**
 * Parse the admin users query string into canonical state. Whitespace-only
 * search values and invalid pages fall back to defaults and are reported so
 * the page can rewrite the URL once with replace.
 */
export function parseAdminUsersSearch(search: string): ParsedAdminUsersSearch {
  const params = new URLSearchParams(normalizeSearch(search))
  const value = emptyAdminUsersSearch()
  const invalid = new Set<string>()

  if (params.has('q')) {
    const q = (params.get('q') ?? '').trim()
    if (q) {
      value.q = q
    } else {
      invalid.add('q')
    }
  }

  if (params.has('page')) {
    const raw = (params.get('page') ?? '').trim()
    if (/^\d+$/.test(raw)) {
      const parsed = Number(raw)
      if (Number.isSafeInteger(parsed) && parsed >= 1) {
        value.page = parsed
      } else {
        invalid.add('page')
      }
    } else {
      invalid.add('page')
    }
  }

  return {
    value,
    invalidKeys: ADMIN_USERS_SEARCH_PARAM_KEYS.filter((key) =>
      invalid.has(key),
    ),
  }
}

/**
 * Serialize canonical admin users state, omitting defaults and empty values so
 * the URL always parses back to the same state.
 */
export function buildAdminUsersSearch(value: AdminUsersSearch): URLSearchParams {
  const params = new URLSearchParams()
  const q = value.q.trim()

  if (q) {
    params.set('q', q)
  }

  if (Number.isSafeInteger(value.page) && value.page >= 2) {
    params.set('page', String(value.page))
  }

  return params
}

interface DialogState {
  mode: UserDialogMode
  user: UserSummary | null
  /** Prepared once when the reset dialog opens; cleared when it closes. */
  generatedPassword?: string
  /** Trigger to restore focus to when closing the dialog. */
  returnFocusTo?: HTMLElement | null
}

export function UsersPage() {
  const location = useLocation()
  const navigate = useNavigate()

  const parsed = useMemo(
    () => parseAdminUsersSearch(location.search),
    [location.search],
  )
  const value = parsed.value
  const urlQ = value.q

  const [searchInput, setSearchInput] = useState(urlQ)
  const debouncedSearchInput = useDebouncedValue(
    searchInput,
    ADMIN_USERS_SEARCH_DEBOUNCE_MS,
  )
  const pendingSearchRef = useRef(false)
  const lastCommittedQRef = useRef(urlQ)

  const [dialog, setDialog] = useState<DialogState | null>(null)

  const writeSearch = useCallback(
    (
      next: AdminUsersSearch,
      options: { replace?: boolean } = {},
    ) => {
      const search = buildAdminUsersSearch(next).toString()

      navigate(
        {
          pathname: location.pathname,
          search: search ? `?${search}` : '',
          hash: location.hash,
        },
        { replace: options.replace ?? false },
      )
    },
    [location.hash, location.pathname, navigate],
  )

  // Keep the URL canonical: drop unknown/invalid params and omit defaults
  // once, without pushing extra browser history entries.
  useEffect(() => {
    const canonical = buildAdminUsersSearch(value).toString()
    const current = normalizeSearch(location.search)

    if (canonical === current && parsed.invalidKeys.length === 0) {
      return
    }

    navigate(
      {
        pathname: location.pathname,
        search: canonical ? `?${canonical}` : '',
        hash: location.hash,
      },
      { replace: true },
    )
  }, [
    location.hash,
    location.pathname,
    location.search,
    navigate,
    parsed.invalidKeys,
    value,
  ])

  // Follow external URL changes (refresh/back-forward/clear), but do not
  // overwrite the raw local draft when our own trimmed commit lands.
  useEffect(() => {
    if (urlQ === lastCommittedQRef.current) {
      return
    }

    lastCommittedQRef.current = urlQ
    pendingSearchRef.current = false
    setSearchInput(urlQ)
  }, [urlQ])

  // Debounce URL writes and API queries together. The visible input keeps raw
  // spaces while typing; only the committed URL/API query is trimmed.
  useEffect(() => {
    if (!pendingSearchRef.current || debouncedSearchInput !== searchInput) {
      return
    }

    const committedQ = debouncedSearchInput.trim()
    pendingSearchRef.current = false

    if (committedQ === urlQ) {
      return
    }

    lastCommittedQRef.current = committedQ
    writeSearch({ ...value, q: committedQ, page: 1 })
  }, [debouncedSearchInput, searchInput, urlQ, value, writeSearch])

  const params = useMemo<AdminUsersParams>(
    () => ({
      q: urlQ || undefined,
      limit: ADMIN_USERS_PAGE_SIZE,
      offset: (value.page - 1) * ADMIN_USERS_PAGE_SIZE,
    }),
    [urlQ, value.page],
  )

  const { data, isPending, isError, isFetching, error, refetch } =
    useAdminUsers(params)

  const users = data?.users ?? []
  const total = data?.total ?? 0
  const pageCount = Math.max(1, Math.ceil(total / ADMIN_USERS_PAGE_SIZE))
  const hasSearch = urlQ !== '' || searchInput.trim() !== ''
  const recoveringPage = useOutOfRangePageRecovery({
    page: value.page,
    pageSize: ADMIN_USERS_PAGE_SIZE,
    total,
    itemCount: users.length,
    isError,
    onRecover: (page) => writeSearch({ ...value, page }, { replace: true }),
  })

  function openCreate(trigger?: HTMLElement | null) {
    setDialog({ mode: 'create', user: null, returnFocusTo: trigger ?? null })
  }

  function openEdit(user: UserSummary, trigger?: HTMLElement | null) {
    setDialog({ mode: 'edit', user, returnFocusTo: trigger ?? null })
  }

  function openResetPassword(user: UserSummary, trigger?: HTMLElement | null) {
    setDialog({
      mode: 'reset',
      user,
      generatedPassword: generatePassword(),
      returnFocusTo: trigger ?? null,
    })
  }

  function clearFilters() {
    pendingSearchRef.current = false
    lastCommittedQRef.current = ''
    setSearchInput('')

    const next = emptyAdminUsersSearch()
    const targetSearch = buildAdminUsersSearch(next).toString()
    if (normalizeSearch(location.search) === targetSearch) {
      return
    }

    const alreadyAtDefaults = value.q === '' && value.page === 1
    writeSearch(next, { replace: alreadyAtDefaults })
  }

  return (
    <section
      data-testid="admin-users-page"
      aria-label="Użytkownicy"
      className="@container flex min-w-0 flex-col gap-4"
    >
      <PageHeader
        title="Użytkownicy"
        description="Twórz konta, zmieniaj role i resetuj hasła."
        actions={
          <Button
            type="button"
            onClick={(event) => openCreate(event.currentTarget)}
          >
            Nowy użytkownik
          </Button>
        }
      />

      <FilterBar
        onClear={clearFilters}
        hasActiveFilters={hasSearch}
      >
        <SearchField
          label="Szukaj użytkownika"
          placeholder="Szukaj po nazwie użytkownika"
          value={searchInput}
          onChange={(next) => {
            pendingSearchRef.current = true
            setSearchInput(next)
          }}
          className="min-w-0 flex-1 basis-64"
        />
      </FilterBar>

      <QueryState
        isPending={isPending || recoveringPage}
        isError={isError}
        error={error}
        onRetry={() => void refetch()}
        errorFallback="Nie udało się pobrać listy użytkowników."
        isEmpty={users.length === 0 && !recoveringPage}
        loading={<LoadingState variant="table" />}
        empty={
          <EmptyState
            title={
              urlQ
                ? 'Brak użytkowników spełniających kryteria wyszukiwania.'
                : 'Brak użytkowników do wyświetlenia.'
            }
            description={
              urlQ
                ? 'Zmień frazę wyszukiwania lub wyczyść filtr.'
                : 'Utwórz pierwsze konto przyciskiem „Nowy użytkownik”.'
            }
          />
        }
      >
        <div className="flex min-w-0 flex-col gap-3">
          {users.length > 0 ? (
            <UserTable
              users={users}
              onEdit={openEdit}
              onResetPassword={openResetPassword}
            />
          ) : null}

          {data && data.total > 0 ? (
            <Pagination
              page={value.page}
              pageCount={pageCount}
              total={data.total}
              onPageChange={(page) => {
                writeSearch({ ...value, page })
              }}
              disabled={isFetching}
            />
          ) : null}
        </div>
      </QueryState>

      <UserDialog
        open={dialog !== null}
        mode={dialog?.mode ?? 'create'}
        user={dialog?.user ?? null}
        generatedPassword={dialog?.generatedPassword ?? ''}
        returnFocusTo={dialog?.returnFocusTo ?? null}
        onOpenChange={(open) => {
          if (!open) {
            setDialog(null)
          }
        }}
      />
    </section>
  )
}
