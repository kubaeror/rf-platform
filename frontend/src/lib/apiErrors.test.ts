import { describe, expect, it } from 'vitest'

import { ApiError } from './api'
import {
  DEFAULT_API_ERROR_MESSAGE,
  SATELLITE_NO_TLE_MESSAGE,
  apiErrorMessage,
} from './apiErrors'

describe('apiErrorMessage', () => {
  it('uses the Polish fallback for unknown values without leaking their text', () => {
    expect(apiErrorMessage(undefined)).toBe(DEFAULT_API_ERROR_MESSAGE)
    expect(apiErrorMessage(null)).toBe(DEFAULT_API_ERROR_MESSAGE)
    expect(apiErrorMessage('raw backend failure')).toBe(
      DEFAULT_API_ERROR_MESSAGE,
    )
    expect(apiErrorMessage(new Error('connection refused by upstream'))).toBe(
      DEFAULT_API_ERROR_MESSAGE,
    )
    expect(apiErrorMessage({ message: 'English detail' })).toBe(
      DEFAULT_API_ERROR_MESSAGE,
    )
    expect(
      apiErrorMessage(
        new ApiError(418, 'teapot', 'I am a teapot in English'),
        'Nie udało się zapisać zmian.',
      ),
    ).toBe('Nie udało się zapisać zmian.')
  })

  it.each([
    [400, 'Nieprawidłowe dane żądania.'],
    [401, 'Sesja wygasła. Zaloguj się ponownie.'],
    [403, 'Brak uprawnień do wykonania tej operacji.'],
    [404, 'Nie znaleziono zasobu.'],
    [409, 'Operacja nie może zostać wykonana z powodu konfliktu danych.'],
    [413, 'Przesłane dane są zbyt duże.'],
    [422, 'Nieprawidłowe dane. Popraw zaznaczone pola.'],
    [429, 'Zbyt wiele żądań. Spróbuj ponownie za chwilę.'],
    [500, 'Wystąpił błąd serwera. Spróbuj ponownie później.'],
    [503, 'Wystąpił błąd serwera. Spróbuj ponownie później.'],
  ])(
    'maps HTTP %i to a Polish message and never leaks the backend message',
    (status, expected) => {
      const raw = `raw English backend error ${status}`
      const message = apiErrorMessage(
        new ApiError(status, 'http_error', raw),
      )

      expect(message).toBe(expected)
      expect(message).not.toContain(raw)
      expect(message).not.toMatch(/English|backend|error/i)
    },
  )

  it.each([
    [
      new ApiError(401, 'invalid_credentials', 'invalid username or password'),
      'Nieprawidłowa nazwa użytkownika lub hasło.',
    ],
    [new ApiError(401, 'unauthorized', 'invalid username or password'), 'Sesja wygasła. Zaloguj się ponownie.'],
    [new ApiError(403, 'forbidden', 'admin role required'), 'Brak uprawnień do wykonania tej operacji.'],
    [new ApiError(404, 'not_found', 'station not found'), 'Nie znaleziono zasobu.'],
    [new ApiError(400, 'validation_error', 'invalid query'), 'Nieprawidłowe dane. Popraw zaznaczone pola.'],
    [new ApiError(409, 'conflict', 'username already exists'), 'Operacja nie może zostać wykonana z powodu konfliktu danych.'],
    [
      new ApiError(409, 'stale_version', 'row version is stale'),
      'Dane zostały zmienione w międzyczasie. Odśwież i spróbuj ponownie.',
    ],
    [
      new ApiError(429, 'rate_limited', 'too many login attempts'),
      'Zbyt wiele żądań. Spróbuj ponownie za chwilę.',
    ],
    [new ApiError(503, 'maintenance_mode', 'service is under maintenance'), 'Trwają prace konserwacyjne. Spróbuj ponownie za chwilę.'],
    [new ApiError(503, 'read_only_mode', 'service is in read-only mode'), 'Tryb tylko do odczytu — zmiany są chwilowo wyłączone.'],
    [new ApiError(404, 'feature_flag_not_found', 'unknown feature flag'), 'Nie znaleziono wybranej flagi systemu.'],
    [new ApiError(400, 'bad_request', 'invalid APRS callsign'), 'Nieprawidłowe dane żądania.'],
    [
      new ApiError(400, 'station_not_found', 'station_id does not exist'),
      'Nie znaleziono wybranej stacji.',
    ],
    [
      new ApiError(400, 'bts_site_not_found', 'bts_site_key does not exist'),
      'Nie znaleziono wybranej stacji bazowej BTS.',
    ],
    [
      new ApiError(422, 'invalid_bts_site_key', 'invalid site key'),
      'Nieprawidłowy identyfikator stacji bazowej BTS.',
    ],
    [
      new ApiError(400, 'satellite_not_found', 'satellite does not exist'),
      'Nie znaleziono wybranej satelity.',
    ],
    [
      new ApiError(
        422,
        'satellite_target_conflict',
        'satellite target cannot be combined',
      ),
      'Cel satelity nie może być łączony z innymi celami watchdoga.',
    ],
    [
      new ApiError(422, 'satellite_has_no_tle', 'satellite has no active TLE'),
      SATELLITE_NO_TLE_MESSAGE,
    ],
  ])('maps known API codes to Polish before status', (error, expected) => {
    const message = apiErrorMessage(error, 'Fallback PL')

    expect(message).toBe(expected)
    expect(message).not.toBe('Fallback PL')
    expect(message).not.toContain(error.message)
  })

  it('falls back to the status message for an unknown code on a known status', () => {
    const message = apiErrorMessage(
      new ApiError(404, 'station_missing', 'Station missing in English'),
    )

    expect(message).toBe('Nie znaleziono zasobu.')
    expect(message).not.toContain('Station missing')
  })

  it('maps network, timeout, and abort failures without echoing raw messages', () => {
    const network = apiErrorMessage(
      new TypeError('Failed to fetch raw network detail'),
    )
    expect(network).toBe(
      'Brak połączenia z serwerem. Sprawdź połączenie z siecią i spróbuj ponownie.',
    )
    expect(network).not.toContain('Failed to fetch')

    const timeout = Object.assign(new Error('request timed out'), {
      name: 'TimeoutError',
    })
    expect(apiErrorMessage(timeout)).toBe(
      'Operacja trwała zbyt długo. Spróbuj ponownie.',
    )

    const abort = new DOMException('The operation was aborted', 'AbortError')
    expect(apiErrorMessage(abort)).toBe(
      'Przerwano oczekiwanie na odpowiedź serwera. Spróbuj ponownie.',
    )
  })
})
