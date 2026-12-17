import { ApiError } from './api'

/** Default Polish fallback for failures without a known user-facing message. */
export const DEFAULT_API_ERROR_MESSAGE = 'Nie udało się wykonać operacji.'

/**
 * Known error codes returned by the API envelopes. Codes are matched before
 * the HTTP status so specific cases read better than the generic category.
 * Backend `message` text is deliberately never used: it may be raw English.
 */
const CODE_MESSAGES: Record<string, string> = {
  invalid_credentials: 'Nieprawidłowa nazwa użytkownika lub hasło.',
  unauthorized: 'Sesja wygasła. Zaloguj się ponownie.',
  session_expired: 'Sesja wygasła. Zaloguj się ponownie.',
  forbidden: 'Brak uprawnień do wykonania tej operacji.',
  not_found: 'Nie znaleziono zasobu.',
  validation_error: 'Nieprawidłowe dane. Popraw zaznaczone pola.',
  unprocessable: 'Nieprawidłowe dane. Popraw zaznaczone pola.',
  bad_request: 'Nieprawidłowe dane żądania.',
  conflict:
    'Operacja nie może zostać wykonana z powodu konfliktu danych.',
  stale_version:
    'Dane zostały zmienione w międzyczasie. Odśwież i spróbuj ponownie.',
  too_many_requests: 'Zbyt wiele żądań. Spróbuj ponownie za chwilę.',
  rate_limited: 'Zbyt wiele żądań. Spróbuj ponownie za chwilę.',
  payload_too_large: 'Przesłane dane są zbyt duże.',
  satellite_has_no_tle:
    'Ten satelita nie ma aktualnych danych TLE — nie można obliczyć przelotów.',
  export_unavailable:
    'Eksport tego zasobu jest chwilowo niedostępny.',
  unknown_export_resource: 'Nieznany zasób eksportu.',
  internal: 'Wystąpił błąd serwera. Spróbuj ponownie później.',
  server_error: 'Wystąpił błąd serwera. Spróbuj ponownie później.',
  network_error:
    'Brak połączenia z serwerem. Sprawdź połączenie z siecią i spróbuj ponownie.',
  timeout: 'Operacja trwała zbyt długo. Spróbuj ponownie.',
}

const STATUS_MESSAGES: Record<number, string> = {
  400: 'Nieprawidłowe dane żądania.',
  401: 'Sesja wygasła. Zaloguj się ponownie.',
  403: 'Brak uprawnień do wykonania tej operacji.',
  404: 'Nie znaleziono zasobu.',
  408: 'Operacja trwała zbyt długo. Spróbuj ponownie.',
  409: 'Operacja nie może zostać wykonana z powodu konfliktu danych.',
  413: 'Przesłane dane są zbyt duże.',
  422: 'Nieprawidłowe dane. Popraw zaznaczone pola.',
  429: 'Zbyt wiele żądań. Spróbuj ponownie za chwilę.',
}

const SERVER_ERROR_MESSAGE =
  'Wystąpił błąd serwera. Spróbuj ponownie później.'
const NETWORK_ERROR_MESSAGE =
  'Brak połączenia z serwerem. Sprawdź połączenie z siecią i spróbuj ponownie.'
const TIMEOUT_MESSAGE = 'Operacja trwała zbyt długo. Spróbuj ponownie.'
const ABORT_MESSAGE =
  'Przerwano oczekiwanie na odpowiedź serwera. Spróbuj ponownie.'

function hasOwn(record: Record<string, string>, key: string): boolean {
  return Object.prototype.hasOwnProperty.call(record, key)
}

function errorName(error: unknown): string | null {
  if (
    error !== null &&
    typeof error === 'object' &&
    'name' in error &&
    typeof (error as { name?: unknown }).name === 'string'
  ) {
    return (error as { name: string }).name
  }

  return null
}

function statusMessage(status: number): string | null {
  if (status >= 500 && status <= 599) {
    return SERVER_ERROR_MESSAGE
  }

  if (hasOwn(STATUS_MESSAGES, String(status))) {
    return STATUS_MESSAGES[status] ?? null
  }

  return null
}

/**
 * Translate any thrown API/network failure into a Polish user-facing message.
 * Raw backend English messages and thrown error text never leak to the UI.
 */
export function apiErrorMessage(
  error: unknown,
  fallback: string = DEFAULT_API_ERROR_MESSAGE,
): string {
  if (error instanceof ApiError) {
    const code = error.code.trim().toLowerCase()

    if (code && hasOwn(CODE_MESSAGES, code)) {
      return CODE_MESSAGES[code] as string
    }

    const mappedStatus = statusMessage(error.status)
    if (mappedStatus) {
      return mappedStatus
    }

    return fallback
  }

  const name = errorName(error)
  if (name === 'AbortError') {
    return ABORT_MESSAGE
  }

  if (name === 'TimeoutError') {
    return TIMEOUT_MESSAGE
  }

  if (error instanceof TypeError) {
    return NETWORK_ERROR_MESSAGE
  }

  return fallback
}
