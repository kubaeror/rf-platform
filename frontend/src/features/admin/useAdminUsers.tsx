import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'

import { apiFetch, type ApiError } from '@/lib/api'
import { labelOf } from '@/lib/labels'
import type { Role, UserResponse, UsersResponse } from '@/types/api'

export interface AdminUsersParams {
  q?: string
  limit?: number
  offset?: number
}

export interface CreateUserInput {
  username: string
  password: string
  role: Role
}

export interface UpdateUserInput {
  role?: Role
  is_active?: boolean
  password?: string
}

export const ADMIN_USERS_QUERY_KEY = ['admin-users'] as const

export const ROLE_LABELS: Record<Role, string> = {
  admin: 'Administrator',
  user: 'Użytkownik',
}

export function roleLabel(role: Role | string | null | undefined): string {
  return labelOf('userRole', role)
}

/** List users for the admin table. The key includes every query parameter. */
export function useAdminUsers(params: AdminUsersParams) {
  return useQuery<UsersResponse>({
    queryKey: ['admin-users', params],
    queryFn: ({ signal }) =>
      apiFetch<UsersResponse>('/api/v1/admin/users', {
        query: params,
        signal,
      }),
  })
}

/** Create a user and refresh every cached admin-users page. */
export function useCreateUser() {
  const queryClient = useQueryClient()

  return useMutation<UserResponse, ApiError, CreateUserInput>({
    mutationFn: (input) =>
      apiFetch<UserResponse>('/api/v1/admin/users', {
        method: 'POST',
        body: input,
      }),
    onSuccess: () => {
      void queryClient.invalidateQueries({ queryKey: ADMIN_USERS_QUERY_KEY })
    },
  })
}

/** Update a user's role, activity, or password and refresh the list. */
export function useUpdateUser() {
  const queryClient = useQueryClient()

  return useMutation<UserResponse, ApiError, { id: string; input: UpdateUserInput }>({
    mutationFn: ({ id, input }) =>
      apiFetch<UserResponse>(`/api/v1/admin/users/${id}`, {
        method: 'PATCH',
        body: input,
      }),
    onSuccess: () => {
      void queryClient.invalidateQueries({ queryKey: ADMIN_USERS_QUERY_KEY })
    },
  })
}
