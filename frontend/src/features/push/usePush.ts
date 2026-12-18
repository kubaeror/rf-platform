import { useQuery } from '@tanstack/react-query'

import { apiFetch } from '@/lib/api'
import type {
  PushConfigResponse,
  PushSubscriptionsResponse,
} from '@/types/api'

export const PUSH_CONFIG_QUERY_KEY = ['push', 'config'] as const
export const PUSH_SUBSCRIPTIONS_QUERY_KEY = ['push', 'subscriptions'] as const

/** Server WebPush availability and the public VAPID key for this session. */
export function usePushConfig(options: { enabled?: boolean } = {}) {
  return useQuery<PushConfigResponse>({
    queryKey: PUSH_CONFIG_QUERY_KEY,
    queryFn: ({ signal }) =>
      apiFetch<PushConfigResponse>('/api/v1/push/config', { signal }),
    enabled: options.enabled ?? true,
  })
}

/** Safe summaries of the signed-in user's registered push subscriptions. */
export function usePushSubscriptions() {
  return useQuery<PushSubscriptionsResponse>({
    queryKey: PUSH_SUBSCRIPTIONS_QUERY_KEY,
    queryFn: ({ signal }) =>
      apiFetch<PushSubscriptionsResponse>('/api/v1/push/subscriptions', {
        signal,
      }),
  })
}
