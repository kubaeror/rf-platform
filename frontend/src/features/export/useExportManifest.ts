import { useQuery } from '@tanstack/react-query'

import { apiFetch } from '@/lib/api'
import type { ExportManifestResponse } from '@/types/api'

export const EXPORT_MANIFEST_QUERY_KEY = ['export', 'manifest'] as const

/** Load the authenticated allowlist of exportable datasets. */
export function useExportManifest() {
  return useQuery({
    queryKey: EXPORT_MANIFEST_QUERY_KEY,
    queryFn: ({ signal }) =>
      apiFetch<ExportManifestResponse>('/api/v1/export/manifest', { signal }),
  })
}
