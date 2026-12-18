import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { renderHook } from '@testing-library/react'
import type { ReactNode } from 'react'
import { afterEach, describe, expect, it, vi } from 'vitest'

import { useAlertEvents } from '@/features/admin/alerts/useAlertEvents'
import { useAdminAudit } from '@/features/admin/audit/useAdminAudit'
import { useRequestLog } from '@/features/admin/requests/useRequestLog'
import { useSlo } from '@/features/admin/slo/useSlo'
import { useAdminUsers } from '@/features/admin/useAdminUsers'
import { useIngestRuns } from '@/features/admin/useIngestRuns'
import { useWebSdrs } from '@/features/admin/web-sdrs/useWebSdrs'
import { useWorkers } from '@/features/admin/workers/useWorkers'
import {
  useWatchdogEvents,
  useWatchdogs,
} from '@/features/watchdogs/useWatchdogs'

afterEach(() => {
  vi.restoreAllMocks()
})

/**
 * Leave the request pending so unmount happens while it is in flight, and
 * capture the signal the hook forwarded to `fetch`.
 */
function stubPendingFetch() {
  let signal: AbortSignal | undefined

  vi.spyOn(globalThis, 'fetch').mockImplementation((_input, init) => {
    signal = init?.signal ?? undefined

    return new Promise<Response>(() => {})
  })

  return {
    get signal() {
      return signal
    },
  }
}

function createWrapper() {
  const queryClient = new QueryClient({
    defaultOptions: {
      queries: { retry: false, gcTime: 0 },
    },
  })

  return function Wrapper({ children }: { children: ReactNode }) {
    return (
      <QueryClientProvider client={queryClient}>{children}</QueryClientProvider>
    )
  }
}

const abortCases: Array<[string, () => unknown]> = [
  ['useAdminUsers', () => useAdminUsers({})],
  ['useAdminAudit', () => useAdminAudit({})],
  ['useRequestLog', () => useRequestLog({})],
  ['useSlo', () => useSlo()],
  ['useIngestRuns', () => useIngestRuns({})],
  ['useWorkers', () => useWorkers()],
  ['useAlertEvents', () => useAlertEvents({})],
  ['useWebSdrs', () => useWebSdrs()],
  ['useWatchdogs', () => useWatchdogs()],
  ['useWatchdogEvents', () => useWatchdogEvents()],
]

describe('admin query abort signals', () => {
  it.each(abortCases)(
    'aborts the in-flight %s request on unmount',
    async (_name, useHook) => {
      const fetch = stubPendingFetch()

      const { unmount } = renderHook(() => useHook(), {
        wrapper: createWrapper(),
      })

      await vi.waitFor(() => expect(fetch.signal).toBeDefined())
      const signal = fetch.signal
      expect(signal?.aborted).toBe(false)

      unmount()

      await vi.waitFor(() => expect(signal?.aborted).toBe(true))
    },
  )
})
