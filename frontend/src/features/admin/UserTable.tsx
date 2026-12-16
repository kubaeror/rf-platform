import { useRef } from 'react'
import { Ellipsis } from 'lucide-react'

import {
  DataTable,
  type DataTableColumn,
} from '@/components/data/data-table'
import { StatusBadge } from '@/components/data/status-badge'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu'
import { EMPTY_VALUE, formatDate, formatDateTime } from '@/lib/format'
import { isKnownLabel } from '@/lib/labels'
import type { UserSummary } from '@/types/api'

import { roleLabel } from './useAdminUsers'

export interface UserTableProps {
  users: UserSummary[]
  onEdit: (user: UserSummary, trigger?: HTMLElement | null) => void
  onResetPassword: (user: UserSummary, trigger?: HTMLElement | null) => void
}

function UserRowActions({
  user,
  onEdit,
  onResetPassword,
}: {
  user: UserSummary
  onEdit: UserTableProps['onEdit']
  onResetPassword: UserTableProps['onResetPassword']
}) {
  const triggerRef = useRef<HTMLButtonElement>(null)

  return (
    <DropdownMenu>
      <DropdownMenuTrigger asChild>
        <Button
          ref={triggerRef}
          type="button"
          variant="ghost"
          size="icon-sm"
          className="pointer-coarse:min-h-11 pointer-coarse:min-w-11"
          aria-label={`Akcje dla ${user.username}`}
        >
          <Ellipsis aria-hidden="true" />
        </Button>
      </DropdownMenuTrigger>
      <DropdownMenuContent align="end">
        <DropdownMenuItem
          onSelect={() => onEdit(user, triggerRef.current)}
        >
          Edytuj
        </DropdownMenuItem>
        <DropdownMenuSeparator />
        <DropdownMenuItem
          onSelect={() => onResetPassword(user, triggerRef.current)}
        >
          Zresetuj hasło
        </DropdownMenuItem>
      </DropdownMenuContent>
    </DropdownMenu>
  )
}

export function UserTable({
  users,
  onEdit,
  onResetPassword,
}: UserTableProps) {
  const columns: DataTableColumn<UserSummary>[] = [
    {
      id: 'username',
      header: 'Nazwa użytkownika',
      mobile: 'title',
      cell: (user) => (
        <span className="font-medium break-words">{user.username}</span>
      ),
    },
    {
      id: 'role',
      header: 'Rola',
      mobile: 'meta',
      cell: (user) => {
        const knownRole = isKnownLabel('userRole', user.role)

        return (
          <span className="inline-flex min-w-0 flex-wrap items-center gap-1">
            <Badge variant={user.role === 'admin' ? 'default' : 'secondary'}>
              {roleLabel(user.role)}
            </Badge>
            {!knownRole && user.role.trim() ? (
              <span className="text-xs break-all text-muted-foreground">
                {user.role}
              </span>
            ) : null}
          </span>
        )
      },
    },
    {
      id: 'status',
      header: 'Status',
      mobile: 'meta',
      cell: (user) => (
        <StatusBadge tone={user.is_active ? 'success' : 'danger'}>
          {user.is_active ? 'Aktywny' : 'Nieaktywny'}
        </StatusBadge>
      ),
    },
    {
      id: 'lastLogin',
      header: 'Ostatnie logowanie',
      mobile: 'body',
      cell: (user) => (
        <span className="text-muted-foreground">
          {user.last_login_at
            ? formatDateTime(user.last_login_at)
            : EMPTY_VALUE}
        </span>
      ),
    },
    {
      id: 'createdAt',
      header: 'Utworzono',
      mobile: 'body',
      cell: (user) => (
        <span className="text-muted-foreground">
          {formatDate(user.created_at)}
        </span>
      ),
    },
    {
      id: 'actions',
      header: 'Akcje',
      align: 'right',
      mobile: 'actions',
      cell: (user) => (
        <UserRowActions
          user={user}
          onEdit={onEdit}
          onResetPassword={onResetPassword}
        />
      ),
    },
  ]

  return (
    <div data-testid="user-table" className="min-w-0">
      <DataTable
        rows={users}
        columns={columns}
        rowKey={(user) => user.id}
        rowTestId={() => 'user-row'}
        ariaLabel="Użytkownicy"
      />
    </div>
  )
}
