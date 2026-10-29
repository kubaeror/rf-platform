import { Ellipsis } from 'lucide-react'

import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu'
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from '@/components/ui/table'
import { EMPTY_VALUE, formatDate, formatDateTime } from '@/lib/format'
import type { UserSummary } from '@/types/api'

import { roleLabel } from './useAdminUsers'

export interface UserTableProps {
  users: UserSummary[]
  onEdit: (user: UserSummary) => void
  onResetPassword: (user: UserSummary) => void
}

export function UserTable({
  users,
  onEdit,
  onResetPassword,
}: UserTableProps) {
  return (
    <Table data-testid="user-table">
      <TableHeader>
        <TableRow>
          <TableHead>Nazwa użytkownika</TableHead>
          <TableHead>Rola</TableHead>
          <TableHead>Status</TableHead>
          <TableHead>Ostatnie logowanie</TableHead>
          <TableHead>Utworzono</TableHead>
          <TableHead className="text-right">Akcje</TableHead>
        </TableRow>
      </TableHeader>
      <TableBody>
        {users.map((user) => (
          <TableRow key={user.id} data-testid="user-row">
            <TableCell className="font-medium">{user.username}</TableCell>
            <TableCell>
              <Badge variant={user.role === 'admin' ? 'default' : 'secondary'}>
                {roleLabel(user.role)}
              </Badge>
            </TableCell>
            <TableCell>
              <Badge variant={user.is_active ? 'secondary' : 'destructive'}>
                {user.is_active ? 'Aktywny' : 'Nieaktywny'}
              </Badge>
            </TableCell>
            <TableCell className="text-muted-foreground">
              {user.last_login_at
                ? formatDateTime(user.last_login_at)
                : EMPTY_VALUE}
            </TableCell>
            <TableCell className="text-muted-foreground">
              {formatDate(user.created_at)}
            </TableCell>
            <TableCell className="text-right">
              <DropdownMenu>
                <DropdownMenuTrigger asChild>
                  <Button
                    type="button"
                    variant="ghost"
                    size="icon-sm"
                    aria-label={`Akcje dla ${user.username}`}
                  >
                    <Ellipsis aria-hidden="true" />
                  </Button>
                </DropdownMenuTrigger>
                <DropdownMenuContent align="end">
                  <DropdownMenuItem onSelect={() => onEdit(user)}>
                    Edytuj
                  </DropdownMenuItem>
                  <DropdownMenuSeparator />
                  <DropdownMenuItem
                    onSelect={() => onResetPassword(user)}
                  >
                    Zresetuj hasło
                  </DropdownMenuItem>
                </DropdownMenuContent>
              </DropdownMenu>
            </TableCell>
          </TableRow>
        ))}
      </TableBody>
    </Table>
  )
}
