import { ApiError } from './api'

/** Default Polish fallback for failures without a known user-facing message. */
export const DEFAULT_API_ERROR_MESSAGE = 'Nie udało się wykonać operacji.'

/** Single user-facing Polish message for a satellite without an active TLE. */
export const SATELLITE_NO_TLE_MESSAGE =
  'Ten satelita nie ma aktualnych danych TLE — nie można obliczyć przelotów.'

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
  satellite_has_no_tle: SATELLITE_NO_TLE_MESSAGE,
  satellite_not_found: 'Nie znaleziono wybranej satelity.',
  satellite_target_conflict:
    'Cel satelity nie może być łączony z innymi celami watchdoga.',
  export_unavailable:
    'Eksport tego zasobu jest chwilowo niedostępny.',
  export_too_large:
    'Eksport przekracza limit 100 000 wierszy. Zawęź filtry i spróbuj ponownie.',
  unknown_export_resource: 'Nieznany zasób eksportu.',
  internal: 'Wystąpił błąd serwera. Spróbuj ponownie później.',
  server_error: 'Wystąpił błąd serwera. Spróbuj ponownie później.',
  network_error:
    'Brak połączenia z serwerem. Sprawdź połączenie z siecią i spróbuj ponownie.',
  timeout: 'Operacja trwała zbyt długo. Spróbuj ponownie.',
  map_view_name_taken: 'Widok o tej nazwie już istnieje.',
  map_view_limit_reached: 'Osiągnięto limit 50 zapisanych widoków.',
  map_view_not_found: 'Nie znaleziono zapisanego widoku.',
  invalid_view_name: 'Podaj nazwę widoku (1–80 znaków).',
  invalid_view_query: 'Nieprawidłowe parametry widoku mapy.',
  invalid_view_update: 'Nie wybrano zmian do zapisania.',
  invalid_default_map_query:
    'Nieprawidłowe parametry domyślnego widoku mapy.',
  invalid_frequency_unit: 'Nieprawidłowa jednostka częstotliwości.',
  invalid_distance_unit: 'Nieprawidłowa jednostka odległości.',
  invalid_entity_type: 'Nieobsługiwany typ ulubionych.',
  invalid_favorite_entity_key: 'Nieprawidłowy identyfikator ulubionego elementu.',
  favorite_entity_not_found: 'Nie znaleziono elementu do dodania do ulubionych.',
  favorite_limit_reached: 'Osiągnięto limit 200 ulubionych.',
  station_not_found: 'Nie znaleziono wybranej stacji.',
  bts_site_not_found: 'Nie znaleziono wybranej stacji bazowej BTS.',
  invalid_bts_site_key:
    'Nieprawidłowy identyfikator stacji bazowej BTS.',
  webpush_not_configured:
    'Powiadomienia WebPush nie są skonfigurowane na serwerze.',
  invalid_push_subscription:
    'Nie udało się zarejestrować subskrypcji powiadomień.',
  push_subscription_limit_reached:
    'Osiągnięto limit 10 subskrypcji powiadomień.',
  maintenance_mode:
    'Trwają prace konserwacyjne. Spróbuj ponownie za chwilę.',
  read_only_mode:
    'Tryb tylko do odczytu — zmiany są chwilowo wyłączone.',
  feature_flag_not_found: 'Nie znaleziono wybranej flagi systemu.',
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
