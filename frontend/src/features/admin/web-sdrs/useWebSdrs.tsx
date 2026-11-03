import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'

import { apiFetch, type ApiError } from '@/lib/api'
import type {
  AdminWebSdrSummary,
  WebSdrCreateInput,
  WebSdrUpdateInput,
  WebSdrsResponse,
} from '@/types/api'

export const ADMIN_WEB_SDRS_QUERY_KEY = ['admin-web-sdrs'] as const

export const WEB_SDR_URL_SCHEME_MESSAGE =
  'Podaj poprawny adres URL zaczynający się od http:// lub https://.'
export const WEB_SDR_URL_PRIVATE_MESSAGE =
  'Adres URL nie może wskazywać na host lokalny ani prywatny.'
export const WEB_SDR_URL_REQUIRED_MESSAGE = 'Adres URL odbiornika jest wymagany.'

function isPrivateIpv4(hostname: string): boolean {
  const parts = hostname.split('.')
  if (parts.length !== 4 || !parts.every((part) => /^\d{1,3}$/.test(part))) {
    return false
  }

  const [first, second] = parts.map(Number)
  if (parts.some((part) => Number(part) > 255)) {
    return false
  }

  return (
    first === 0 ||
    first === 10 ||
    first === 127 ||
    (first === 169 && second === 254) ||
    (first === 172 && second >= 16 && second <= 31) ||
    (first === 192 && second === 168) ||
    (first >= 224 && first <= 239)
  )
}

function isPrivateHostname(hostname: string): boolean {
  const host = hostname.toLowerCase().replace(/^\[|\]$/g, '')

  if (host === 'localhost' || host.endsWith('.localhost')) {
    return true
  }

  if (host.includes(':')) {
    if (host === '::' || host === '::1') {
      return true
    }
    if (host.startsWith('::ffff:')) {
      // `URL` normalizes an IPv4-mapped address to `::ffff:7f00:1`.
      const groups = host.slice('::ffff:'.length).split(':')
      if (groups.length === 2) {
        const high = Number.parseInt(groups[0] ?? '', 16)
        const low = Number.parseInt(groups[1] ?? '', 16)
        if (Number.isFinite(high) && Number.isFinite(low)) {
          return isPrivateIpv4(
            [high >> 8, high & 0xff, low >> 8, low & 0xff].join('.'),
          )
        }
      }

      return isPrivateIpv4(host.slice('::ffff:'.length))
    }

    const firstGroup = host.split(':')[0] ?? ''
    const value = Number.parseInt(firstGroup, 16)
    if (!Number.isFinite(value)) {
      return false
    }

    // Unique local fc00::/7, link-local fe80::/10, multicast ff00::/8.
    return (
      (value & 0xfe00) === 0xfc00 ||
      (value & 0xffc0) === 0xfe80 ||
      (value & 0xff00) === 0xff00
    )
  }

  return isPrivateIpv4(host)
}

/**
 * Client-side mirror of the API's structural WebSDR URL check.
 *
 * The API and worker remain authoritative; this only provides an immediate
 * Polish validation message in the dialog.
 */
export function validateWebSdrUrl(raw: string): string | null {
  const value = raw.trim()
  if (!value) {
    return WEB_SDR_URL_REQUIRED_MESSAGE
  }

  let url: URL
  try {
    url = new URL(value)
  } catch {
    return WEB_SDR_URL_SCHEME_MESSAGE
  }

  if (url.protocol !== 'http:' && url.protocol !== 'https:') {
    return WEB_SDR_URL_SCHEME_MESSAGE
  }

  if (isPrivateHostname(url.hostname)) {
    return WEB_SDR_URL_PRIVATE_MESSAGE
  }

  return null
}

/** Every curated receiver, including inactive ones. */
export function useWebSdrs() {
  return useQuery<WebSdrsResponse>({
    queryKey: ADMIN_WEB_SDRS_QUERY_KEY,
    queryFn: ({ signal }) =>
      apiFetch<WebSdrsResponse>('/api/v1/admin/web-sdrs', { signal }),
  })
}

export function useCreateWebSdr() {
  const queryClient = useQueryClient()

  return useMutation<AdminWebSdrSummary, ApiError, WebSdrCreateInput>({
    mutationFn: (input) =>
      apiFetch<AdminWebSdrSummary>('/api/v1/admin/web-sdrs', {
        method: 'POST',
        body: input,
      }),
    onSuccess: () => {
      void queryClient.invalidateQueries({ queryKey: ADMIN_WEB_SDRS_QUERY_KEY })
    },
  })
}

export function useUpdateWebSdr() {
  const queryClient = useQueryClient()

  return useMutation<
    AdminWebSdrSummary,
    ApiError,
    { id: string; input: WebSdrUpdateInput }
  >({
    mutationFn: ({ id, input }) =>
      apiFetch<AdminWebSdrSummary>(`/api/v1/admin/web-sdrs/${id}`, {
        method: 'PATCH',
        body: input,
      }),
    onSuccess: () => {
      void queryClient.invalidateQueries({ queryKey: ADMIN_WEB_SDRS_QUERY_KEY })
    },
  })
}

export function useDeleteWebSdr() {
  const queryClient = useQueryClient()

  return useMutation<void, ApiError, string>({
    mutationFn: (id) =>
      apiFetch<void>(`/api/v1/admin/web-sdrs/${id}`, {
        method: 'DELETE',
      }),
    onSuccess: () => {
      void queryClient.invalidateQueries({ queryKey: ADMIN_WEB_SDRS_QUERY_KEY })
    },
  })
}
