import { toast } from 'sonner'

import { saveBlob } from '@/features/export/download'
import { apiDownload } from '@/lib/api'
import { apiErrorMessage } from '@/lib/apiErrors'
import type { ChirpParams } from '@/types/api'

/**
 * Download a CHIRP CSV for the given filters.
 *
 * The API supplies the filename through `Content-Disposition`; the shared
 * blob saver hands it to a temporary anchor and releases the object URL
 * immediately. Failures are mapped to Polish user-facing toasts instead of
 * leaking raw backend/network error text or an unhandled rejection.
 */
export async function exportChirp(params: ChirpParams): Promise<void> {
  try {
    const { blob, filename } = await apiDownload(
      '/api/v1/export/chirp',
      { limit: 5000, ...params },
    )

    saveBlob(blob, filename)

    toast.success('Wyeksportowano plik CHIRP')
  } catch (error) {
    toast.error(
      apiErrorMessage(error, 'Nie udało się wyeksportować pliku CHIRP.'),
    )
  }
}
