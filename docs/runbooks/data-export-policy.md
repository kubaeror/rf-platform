# Polityka eksportu danych

Ten dokument opisuje zasady bezpiecznego eksportu danych z RF Platform.
Eksporty są dostępne wyłącznie po uwierzytelnieniu, są tylko do odczytu,
ograniczone twardym limitem wierszy i nigdy nie zawierają surowych payloadów
(`raw`), pól kontaktowych ani danych osobowych.

## Endpointy eksportu

| Endpoint | Zakres | Formaty | Filtr `as_of` |
| --- | --- | --- | --- |
| `GET /api/v1/export/stations` | stacje UKE z bezpiecznej listy pól | `geojson` (domyślnie), `csv`, `kml`, `gpx` | obsługiwany: snapshot historyczny z `station_state_history` / `station_channel_state_history` |
| `GET /api/v1/export/repeaters` | bieżące live repeaters (BrandMeister / FM Poland) | `geojson` (domyślnie), `csv`, `kml`, `gpx` | odrzucany `400` (`as_of is not supported for live data`) |
| `GET /api/v1/export/chirp` | kanały nadawcze stacji w formacie CHIRP CSV | `csv` | obsługiwany jak wcześniej |

Wspólne parametry i walidacja:

- `format`: `geojson` (domyślnie, także pusty), `csv`, `kml` lub `gpx`; inna
  wartość zwraca `400`. Format `json` nie jest akceptowany w tych endpointach.
- `limit`: `1..5000`, domyślnie `1000`; wartość poza zakresem zwraca `400`.
  Limit obcina wynik — nie ma paginacji `offset` ani cichego przekroczenia.
  Zawęź filtry, jeśli wynik jest większy.
- `bbox`: `min_lon,min_lat,max_lon,max_lat` w WGS84, z walidacją zakresów i
  kolejności (jak w istniejących endpointach stacji i live).
- `q`, `kind`, `status`, `source_type` są normalizowane (puste traktowane jak
  brak filtra); `status`/`source_type`/`kind` dopasowują dokładnie.
- `freq_min_hz` / `freq_max_hz` (tylko stacje): nieujemne, `min <= max`;
  dopasowują stacje z kanałem nadawczym (`TX`, `LINK` lub `BROADCAST`) o
  `freq_tx_hz` w zakresie, spójnie z eksportem CHIRP i skanerem. Przy `as_of`
  używany jest najnowszy stan kanału na dzień lub przed datą.
- `as_of` (tylko stacje): `YYYY-MM-DD`, nie wcześniej niż `2026-01-01`
  (błędny format `400`, data przed minimum `422`); odczyt pochodzi wyłącznie z
  tabel historii stanu, nigdy z bieżących wierszy.

Nagłówki odpowiedzi (każdy format):

- `Content-Type`: `application/geo+json`, `text/csv; charset=utf-8`,
  `application/vnd.google-earth.kml+xml` albo `application/gpx+xml`.
- `Content-Disposition: attachment; filename="rf-stations-YYYYMMDD.<ext>"`
  albo `rf-repeaters-YYYYMMDD.<ext>` (dla stacji z `as_of` data pochodzi z
  `as_of`; w przeciwnym razie z bieżącej daty UTC). Nazwa jest sanityzowana
  do znaków `[A-Za-z0-9._-]`.
- `Cache-Control: no-store` oraz `X-Content-Type-Options: nosniff`.

## Bezpieczne listy pól i brak `raw`

Eksport stacji (`/api/v1/export/stations`) wybiera wyłącznie pola:

`id`, `station_name`, `callsign`, `station_kind`, `network_type`,
`source_type`, `status`, `location` (w CSV jako `lat`, `lon`, w GeoJSON jako
geometria `Point`), `location_name`, `location_precision`, `teryt_code`,
`valid_to`, `data_quality`.

Kolumny CSV stacji, w tej kolejności:
`id,station_name,callsign,station_kind,network_type,source_type,status,lat,lon,location_name,location_precision,teryt_code,valid_to,data_quality`.

Eksport live repeaterów (`/api/v1/export/repeaters`) wybiera wyłącznie pola:

`id`, `callsign`, `name`, `source_type`, `freq_tx_hz`, `freq_rx_hz`, `mode`,
`status`, `location` (jako `lat`/`lon` lub geometria), `location_name`,
`last_seen_at`.

Kolumny CSV repeaterów:
`id,callsign,name,source_type,freq_tx_hz,freq_rx_hz,mode,status,lat,lon,location_name,last_seen_at`.

Nigdy nie są eksportowane:

- `raw`, `payload`, `summary` ani inne surowe rekordy źródłowe;
- `source_file`, `source_url`, `source_record_id`, metadane operatora i
  kontaktowe (w tym nazwa/NIP operatora, `description` i `website`
  repeatera, `source_id` repeatera);
- dane osobowe, adresy e-mail, telefony, adresy IP ani sekrety.

CSV cytuje pola zawierające przecinek, cudzysłów, CR lub LF (cudzysłów jest
podwajany). KML/GPX są poprawnie escapowane XML (`& < > " '`). W KML/GPX
nazwa punktu to `station_name ?? callsign ?? id` (dla repeaterów
`name ?? callsign ?? id`), a opis zawiera wyłącznie typ/tryb i status oraz
bezpieczne częstotliwości — bez pól wrażliwych. Rekordy bez współrzędnych
pozostają w CSV (puste `lat`/`lon`) i GeoJSON (geometria `null`), natomiast w
KML/GPX punkty bez lokalizacji są pomijane.

## Bramki źródeł i zakres danych

Każdy eksport respektuje `source_catalog`: wiersze są zwracane tylko wtedy,
gdy źródło ma `enabled = true` oraz `license_status = 'approved'`. Źródło
wyłączone, oczekujące (`pending`) lub odrzucone (`rejected`) daje pusty wynik
(nagłówek CSV lub pusta kolekcja GeoJSON), bez błędu ujawniającego szczegóły.

- Eksport stacji obejmuje wyłącznie stacje UKE (źródła `UKE_PL` w
  `source_catalog`, np. `RRL`, `RADIOLINK`, `PWP`, `BROADCAST_RADIO`,
  `BROADCAST_TV`, `AMATEUR`, `AIRPORT`, `GSM`, `PKP`, `REGISTRY`).
- Eksport repeaterów obejmuje wyłącznie live repeaters z zatwierdzonych źródeł
  `BRANDMEISTER` i `FM_POLAND`.
- Zewnętrzne źródła (OpenStreetMap, OpenCelliD, SatNOGS, PZK, AllStarLink,
  SIPAM, EMODnet, źródła link-out i pozostałe warstwy otwartych danych) są
  wyłączone z eksportów stacji i repeaterów. Eksporty nie łączą ich z
  rekordami UKE ani nie tworzą z nich plików zbiorczych.

## BTS — wstrzymany eksport plikowy (BTS-D08)

Dane BTS (`BTS_MATCH`, w tym warstwa pochodząca z OpenCelliD) są objęte
**CC BY-SA 4.0** z klauzulą ShareAlike oraz zasadą izolacji surowych źródeł
(raw-source isolation). Z uwagi na obowiązki licencyjne i ochronę danych
źródłowych **nie ma i nie wolno dodawać eksportu plikowego BTS** (CSV,
GeoJSON, KML, GPX ani zbiorczego pobierania) do czasu prawnej akceptacji i
decyzji **BTS-D08**. Dotyczy to również ukrytego endpointu, parametru
eksportu czy manifestu z zasobem BTS dostępnym do pobrania.

Do czasu decyzji BTS-D08 interfejs może pokazywać wyłącznie pojedynczy
widok/raport BTS z pełną atrybucją (UKE — CC BY 4.0; OpenCelliD — dokładna
atrybucja CC BY-SA 4.0, z oznaczeniem pozycji szacowanej) i adnotacją, że
raport jest do użytku wewnętrznego, bez przycisku pobierania pliku. Manifest
eksportu/szukajka nie mogą oferować BTS jako dostępnego zasobu. Każda zmiana
tej polityki wymaga najpierw pisemnej akceptacji prawnej i aktualizacji
dokumentu.

## Atrybucja i licencje

- Dane UKE są udostępniane na licencji CC BY 4.0 — przy ponownym użyciu należy
  podać źródło UKE i link do datasetu.
- Live repeaters BrandMeister i FM Poland wymagają atrybucji odpowiednio
  BrandMeister (link do brandmeister.network) i FM Poland (link do
  fm-poland.pl); eksport nie usuwa ani nie zmienia tych wymagań.
- Pliki eksportu nie zawierają nagłówków licencyjnych per wiersz; użytkownik
  pobierający plik musi zachować atrybucję źródeł widoczną w UI i w
  `source_catalog`. Nie wolno zmieniać licencji ani usuwać atrybucji przy
  dalszym rozpowszechnianiu.
- Źródła z ShareAlike (np. OpenCelliD/BTS) nie są objęte tym eksportem.

## RODO i minimalizacja danych

Eksporty zawierają wyłącznie techniczne dane stacji i repeaterów z jawnych
list dozwolonych pól. Nie zawierają danych osobowych, danych kontaktowych
operatorów, adresów e-mail, telefonów, adresów IP ani surowych rekordów
źródłowych. Dostęp jest uwierzytelniony (sesja + CSRF dla zmian; eksporty są
bezpiecznymi `GET`), odpowiedzi mają `Cache-Control: no-store` i
`X-Content-Type-Options: nosniff`, a treść eksportu nie jest logowana. Limity
`1..5000` i filtry przestrzenne/czasowe ograniczają zakres pobierania danych.
