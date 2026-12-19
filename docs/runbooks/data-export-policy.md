# Polityka eksportu danych

Ten dokument opisuje zasady bezpiecznego eksportu danych z RF Platform.
Eksporty są dostępne wyłącznie po uwierzytelnieniu, są tylko do odczytu,
ograniczone twardym limitem wierszy i nigdy nie zawierają surowych payloadów
(`raw`), pól kontaktowych ani danych osobowych.

## Endpointy eksportu

| Endpoint | Zakres | Formaty | Filtr `as_of` |
| --- | --- | --- | --- |
| `GET /api/v1/export/manifest` | allowlista zasobów, formatów, parametrów, limitów, licencji i atrybucji (z `bts` jako niedostępnym) | JSON | brak |
| `GET /api/v1/export/dataset` | uniwersalny zrzut jednego zasobu z allowlisty | `json`, `csv`, oraz `geojson`/`kml`/`gpx` dla zasobów z geometrią punktową | tylko `stations`; zasoby bieżące odrzucają `400` |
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

## Uniwersalny zrzut danych (manifest + `/export/dataset`)

`GET /api/v1/export/manifest` zwraca `ExportManifestResponse`
(`generated_at`, `resources`). Każdy zasób ma `key`, polską etykietę `label`,
`formats`, `max_rows: 5000`, `default_rows: 1000`, listę `params`
(`name`, `kind`: `string`/`number`/`date`/`enum`/`bbox`, `required`, `values`),
`geometry`, `license`, `attribution`, `available` oraz `unavailable_reason`.
Manifest jest dostępny wyłącznie po uwierzytelnieniu i nie zwraca danych
wierszowych.

Allowlista zasobów (`GET /api/v1/export/dataset?resource=<key>`):

| Zasób | Etykieta | Formaty | Filtr `as_of` / źródło |
| --- | --- | --- | --- |
| `stations` | Stacje UKE | `json`, `csv`, `geojson`, `kml`, `gpx` | tylko `stations`: migawka historyczna; bramka źródeł UKE |
| `live-repeaters` | Przemienniki (live) | `json`, `csv`, `geojson`, `kml`, `gpx` | bieżące; BrandMeister/FM Poland |
| `live-sondes` | Sondy meteo (live) | `json`, `csv`, `geojson`, `kml`, `gpx` | bieżące; SondeHub |
| `live-aprs` | APRS (live) | `json`, `csv`, `geojson`, `kml`, `gpx` | bieżące; APRS-IS (bez komentarzy, pogody i telemetrii) |
| `live-mesh` | Węzły mesh (live) | `json`, `csv`, `geojson`, `kml`, `gpx` | bieżące; Meshtastic/MeshCore |
| `web-sdrs` | Odbiorniki WebSDR | `json`, `csv`, `geojson`, `kml`, `gpx` | bieżące; WebSDR |
| `open-data/operators` | Operatorzy telekomunikacyjni | `json`, `csv` | bieżące; UKE_TELECOM_OPERATORS (CC0 1.0) |
| `open-data/equipment` | Rejestr urządzeń radiowych | `json`, `csv` | bieżące; UKE_UNLICENSED_EQUIPMENT (CC BY 4.0) |
| `open-data/numbering` | Plany numeracji UKE | `json`, `csv` | bieżące; UKE_NUMBERING (CC0 1.0) |
| `open-data/dab` | Radiofonia DAB+ | `json`, `csv`, `geojson`, `kml`, `gpx` | bieżące; UKE_DAB (CC BY 4.0) |
| `open-data/dvb` | Telewizja DVB-T | `json`, `csv`, `geojson`, `kml`, `gpx` | bieżące; UKE_DVB; eksperyment 5G ukryty |
| `open-data/air-quality` | Jakość powietrza GIOŚ | `json`, `csv`, `geojson`, `kml`, `gpx` | bieżące; GIOS (CC BY 4.0) |
| `open-data/amateur` | Sieci amatorskie | `json`, `csv`, `geojson`, `kml`, `gpx` | bieżące; PZK/AllStarLink z opt-outami |
| `open-data/maritime` | Dane morskie (SIPAM) | `json`, `csv`, `geojson`, `kml`, `gpx` | bieżące; SIPAM (CC BY 3.0 PL) |
| `open-data/atlas` | Sondy RIPE Atlas | `json`, `csv`, `geojson`, `kml`, `gpx` | bieżące; RIPE_ATLAS |
| `satellites` | Katalog satelitów | `json`, `csv` | bieżące; CelesTrak/SatNOGS |
| `analytics/coverage` | Pokrycie (analityka) | `json`, `csv` | bieżące; agregaty UKE z kolumną `section` |
| `bts` | Stacje bazowe BTS | brak (`formats: []`) | **niedostępny** — eksport wstrzymany do decyzji prawnej BTS-D08 |

Walidacja i kontrakt `GET /api/v1/export/dataset`:

- `resource` musi należeć do allowlisty; inaczej `400` z kodem
  `unknown_export_resource`. Zasób `bts` zwraca `409` z kodem
  `export_unavailable` i powodu BTS-D08, bez żadnych danych.
- `format` musi być obsługiwany przez zasób (inaczej `400`). `satellites` i
  `analytics/coverage` obsługują wyłącznie `json` i `csv` (bez geometrii).
- `limit`: liczba całkowita `1..5000`, domyślnie `1000`; zapytanie ma twardy
  `LIMIT limit` i pobiera co najwyżej `limit + 1` wierszy do wykrycia
  przycięcia. JSON zawiera metadane `{ resource, generated_at, row_count,
  limit, truncated, license, attribution, gated, items }`.
- Parametry filtrów odpowiadają istniejącym endpointom listującym (walidowane
  tymi samymi regułami: bbox, zakresy częstotliwości, enumy, daty, limity
  znaków). Nieznane klucze zwracają `400`. `as_of` jest przyjmowany tylko dla
  `stations`; zasoby bieżące odrzucają `as_of` z `400`. Dla `stations` wynik z
  `as_of` pochodzi wyłącznie z migawek historii. Dla `live-aprs` parametr
  `since` to całkowita liczba godzin z zakresu `1..48` (domyślnie `24`);
  wartość niecałkowita lub poza zakresem zwraca `400`.
- CSV ma nagłówek z jawną listą kolumn, cytowanie pól przez wspólny
  `csv_field` (RFC 4180) i kolumny `license,attribution`, jeśli nie występują
  już w wierszach (dla źródeł wieloźródłowych licencja/atrybucja są per wiersz).
  GeoJSON to `FeatureCollection` z bezpiecznymi `properties`, a KML/GPX korzysta
  ze wspólnego renderera `export.rs` (bez duplikowania writerów i escapowania).
- Dla `analytics/coverage` JSON/CSV to płaska lista wierszy agregatów z jawną
  kolumną `section` (`totals`, `by_source`, `by_band`, `by_region`,
  `by_operator`, `quality`, `freshness`). **`analytics/coverage` pozostaje
  niebramkowany**: jest pochodnym agregatem aktywnych stacji UKE i celowo
  odzwierciedla semantykę `GET /api/v1/analytics/coverage` z Task 6 (opcjonalne
  filtry `band`, `region`, `operator`, `source`; brak bramki
  `source_catalog` na poziomie wierszy agregatu).
- Nagłówki odpowiedzi: `Content-Type` wg formatu,
  `Content-Disposition: attachment; filename="rf-<slug>-YYYYMMDD.<ext>"`,
  `Cache-Control: no-store`, `X-Content-Type-Options: nosniff`.
- Źródła wyłączone, oczekujące (`pending`) lub odrzucone są bramkowane tak jak
  listy: eksport zwraca wtedy puste dane (`200`, pusta lista/CSV z nagłówkiem) z
  `gated: true` w metadanych JSON. Żadna projekcja nie zawiera `raw`, source
  files/URLs, komentarzy APRS, danych kontaktowych ani pól osobowych; `raw`
  nigdy nie jest wybierane z bazy.

Uwagi licencyjne dla zasobów otwartych danych:

- `open-data/amateur` zachowuje licencje i atrybucje per sieć/źródło w wierszach.
  PZK jest dostępny wyłącznie w prywatnym, wewnętrznym i niekomercyjnym
  wdrożeniu: eksport przez uwierzytelniony endpoint `open-data/amateur` **nie
  jest eksportem publicznym** ani nie służy monetyzacji, a wiersze PZK są
  uwzględniane tylko wtedy, gdy bramka źródła PZK jest zatwierdzona i
  respektowane są opt-outy. Przy publicznym lub komercyjnym użyciu należy
  wyłączyć PZK i usunąć jego warstwę; plików nie wolno udostępniać publicznie.
  AllStarLink jest objęty CC BY-SA 4.0 (atrybucja i ShareAlike przy dalszym
  rozpowszechnianiu).
- `open-data/atlas` (RIPE Atlas) jest przeznaczony do badań i użycia
  niekomercyjnego; użycie komercyjne wymaga uprzedniej zgody RIPE NCC.
- `open-data/maritime` obejmuje wyłącznie bezpieczne cechy SIPAM (CC BY 3.0 PL)
  bez tekstów CC BY-NC-SA; warstwy EMODnet można dodać osobną decyzją.
- `satellites` łączy metadane CelesTrak (usage policy) i SatNOGS (CC BY-SA
  4.0); `satellites` i `analytics/coverage` nie mają geometrii i są dostępne
  wyłącznie jako `json`/`csv`.
- `bts` pozostaje niedostępny w manifeście i na endpointcie (`409`
  `export_unavailable`) do decyzji BTS-D08.

W aplikacji ten dokument ma odzwierciedlenie w trasie `/export/policy`
(„Polityka eksportu danych”), linkowanej z `/export`; `docs/runbooks/data-export-policy.md`
pozostaje źródłem prawdy, a widok w aplikacji renderuje jego streszczenie
(zakres, limity, bramki, `analytics/coverage` bez bramki, BTS-D08, PZK,
RODO/brak `raw`).
