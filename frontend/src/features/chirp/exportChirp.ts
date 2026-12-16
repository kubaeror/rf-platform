import { toast } from 'sonner'

import { apiDownload } from '@/lib/api'
import { apiErrorMessage } from '@/lib/apiErrors'
import type { ChirpParams } from '@/types/api'

/**
 * Download a CHIRP CSV for the given filters.
 *
 * The API supplies the filename through `Content-Disposition`; the blob is
 * handed to a temporary anchor and the object URL is released immediately.
 * Failures are mapped to Polish user-facing toasts instead of leaking raw
 * backend/network error text or an unhandled rejection.
 */
export async function exportChirp(params: ChirpParams): Promise<void> {
  try {
    const { blob, filename } = await apiDownload(
      '/api/v1/export/chirp',
      { limit: 5000, ...params },
    )

    const url = URL.createObjectURL(blob)
    const anchor = document.createElement('a')

    anchor.href = url
    anchor.download = filename
    anchor.rel = 'noopener'
    anchor.style.display = 'none'

    document.body.appendChild(anchor)
    anchor.click()
    anchor.remove()
    URL.revokeObjectURL(url)

    toast.success('Wyeksportowano plik CHIRP')
  } catch (error) {
    toast.error(
      apiErrorMessage(error, 'Nie udało się wyeksportować pliku CHIRP.'),
    )
  }
}
