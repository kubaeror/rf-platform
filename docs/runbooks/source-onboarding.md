# Onboarding źródeł danych

Ten runbook jest obowiązkową listą kontrolną przed dodaniem albo włączeniem
nowego źródła danych w RF Platform. Każdy punkt trzeba odhaczyć w PR. Nowe
źródło startuje zawsze z `enabled = false` i `license_status = 'pending'`;
włączenie następuje dopiero po zamknięciu bramki prawnej, RODO i technicznej.

## Bramka katalogu źródeł

`scripts/check-source-catalog.sh` sprawdza katalog `source_catalog` i jest
uruchamiany w CI w jobie `migrations` w kroku `Check source catalog gates`,
po migracjach oraz bootstrapie ról. Skrypt preferuje `OWNER_DATABASE_URL`, a
gdy go nie ma, używa `DATABASE_URL`; nie wypisuje adresu URL ani hasła i nie
sprawdza wartości sekretów w środowisku. Korzysta z `parse_database_url` i
`require_python3` z `scripts/lib-db.sh` oraz z `psql` z fallbackiem do
kontenera PostGIS. Na czystej zmigrowanej bazie wypisuje `source catalog ok`
i kończy się kodem 0; naruszenia zwracają czytelne linie z kluczem źródła i
nazwą reguły oraz kod 1.

Bramka wymaga:

- każde źródło z `enabled = true` ma `license_status = 'approved'`;
- każde źródło z `license_status = 'pending'` ma `enabled = false`;
- każde źródło z `enabled = true` ma niepusty `name`;
- dla kategorii spoza `UKE_PL` i `UKE_OPEN_DATA` wymagane są niepuste
  `license` oraz `attribution` (również dla źródeł wyłączonych);
- źródło z `license_status = 'approved'` i `auth_mode` z `FREE_KEY`,
  `RESTRICTED` albo `PAID` ma niepusty `api_key_env` (wartość zmiennej nie
  jest sprawdzana; sekret żyje wyłącznie w runtime).

Historyczne wyjątki seedów, których nie wolno kopiować dla nowych źródeł:
`MESHTASTIC` jest jedynym dozwolonym wierszem `enabled = true` z
`license_status = 'pending'` (stan z C6 jest przypięty przez
`scripts/check-schema.sql`) i tylko z dokładnymi wartościami historycznymi:
`license = 'Public MQTT; no explicit data licence; MeshMap.net code AGPL-3.0'`
oraz `attribution = 'Meshtastic MQTT via MeshMap.net (https://meshmap.net/)'`.
`BRANDMEISTER`, `FM_POLAND` i `SONDEHUB` mają historyczne `license = NULL` i
`attribution = NULL`, a `BRANDMEISTER_TALKGROUPS` ma `license = NULL` i
`attribution = 'Dane: BrandMeister'`; wyjątek obejmuje wyłącznie tę dokładną
parę wartości — zmiana lub nowa pusta wartość na tym samym kluczu włącza pełną
bramkę. Każdy inny wiersz, w tym nowy, musi spełniać wszystkie reguły.

## Lista kontrolna

### 1. Bramka prawna

- [ ] **Bramka prawna:** zidentyfikuj licencję lub regulamin źródła, potwierdź
      pisemną zgodę, jeśli jest wymagana, i zapisz w `source_catalog`: `key`,
      `name`, `category`, `license`, `attribution` (dokładny tekst),
      `terms_url`, `license_status` (`pending` → `approved` tylko po zgodzie),
      `privacy_review`, `data_freshness`, `stale_after_secs`,
      `refresh_interval_secs`, `daily_budget`, `auth_mode`, `api_key_env`.
      Źródło startuje `enabled = false`.
- [ ] `license_status = 'approved'` ustawiaj wyłącznie po zapisaniu pisemnej
      zgody albo potwierdzonych warunków licencji w tickecie i PR (link do
      zgody/regulaminu); przy braku zgody pozostaje `pending`, a źródło
      pozostaje wyłączone (`enabled = false`).
- [ ] `enabled = true` może pojawić się dopiero razem z
      `license_status = 'approved'`; źródło `pending` lub `rejected` nigdy nie
      jest włączone.
- [ ] Dla `auth_mode` wymagającego klucza (`FREE_KEY`, `RESTRICTED`, `PAID`)
      podaj nazwę zmiennej środowiskowej w `api_key_env`; nie wpisuj wartości
      sekretu do katalogu.

### 2. RODO

- [ ] Oceń, czy źródło zawiera dane osobowe lub wrażliwe; wynik oceny zapisz
      w `privacy_review` razem z zakresem przetwarzania i podstawą minimalizacji.
- [ ] Nie przechowuj i nie zwracaj pól kontaktowych, adresów prywatnych, IP
      ani surowych zgłoszeń społecznościowych; usuń je przed zapisem w workerze
      oraz z API, MVT, UI i eksportów.
- [ ] Udokumentuj minimalizację pól (co jest odrzucane, gdzie i jakim testem
      jest to pilnowane) w `privacy_review` i opisie PR.
- [ ] Dla źródeł społecznościowych zapewnij obsługę opt-outów przed każdym
      upsertem i opisz ją w runbooku oraz testach.

### 3. Architektura

- [ ] Użyj własnych tabel źródła z izolacją od UKE; dane zewnętrzne nie mogą
      nadpisywać ani mieszać się z `stations`, `station_channels` i
      `network_sites`.
- [ ] Worker umieść w `worker-runtime` (sieć, budżet, conditional GET,
      retencja i heartbeaty przez `fetch-runtime`) albo w `live-workers` dla
      strumieni czasu rzeczywistego; nie omijaj wspólnego engine'u budżetu.
- [ ] Dodaj migrację schematu, seed `source_catalog` (`enabled = false`,
      `license_status = 'pending'`) i `worker_catalog` oraz wpis w
      `source_freshness`, jeśli źródło go wymaga.
- [ ] Zaktualizuj granty i ich weryfikację: `scripts/bootstrap-db-roles.sh`,
      `scripts/check-db-roles.sh`, `deploy/db/README.md` oraz odpowiednie
      asercje w `scripts/check-schema.sql`/`scripts/check-constraints.sql`.
- [ ] Zaktualizuj dokumentację operacyjną (`README.md`, `deploy/coolify.md`,
      ten runbook) i opisz nowe tabele, endpointy oraz worker.

### 4. API/MVT/UI

- [ ] Endpointy i warstwy MVT sprawdzają
      `source_catalog.enabled AND license_status = 'approved'`; źródło
      wyłączone, `pending` albo `rejected` zwraca brak danych (zgodnie z
      konwencją endpointu), nigdy wierszy.
- [ ] Jawnie rozróżnij semantykę current-only i `as_of` (jeśli obsługiwane);
      źródło current-only musi odrzucać `as_of` z czytelnym błędem.
- [ ] Nigdy nie zwracaj `raw`, surowych payloadów ani pól osobowych w API,
      MVT, UI ani eksportach.
- [ ] Popupy i linki pokazują atrybucję, licencję i `terms_url`; dodaj wariant
      UI „oczekuje na zgodę” dla źródła `pending`/wyłączonego, bez danych.
- [ ] Dodaj nową sekcję/etykietę interfejsu po polsku oraz tłumaczenia i
      spójne nazewnictwo w nawigacji i legendzie.

### 5. Testy

- [ ] Testy jednostkowe parserów źródła (poprawne wiersze, odrzucane pola
      wrażliwe, brak `raw`, granice i puste dane).
- [ ] Testy `#[sqlx::test]` albo ignored DB dla bramki: `disabled`/`pending`
      daje brak danych, izolacja od źródeł UKE i innych źródeł, brak `raw`,
      oraz zachowanie `enabled = true` + `license_status = 'approved'`.
- [ ] Testy tile/API (MVT i endpointy list/szczegółów) dla danych, gatingu i
      atrybucji licencji.
- [ ] Testy frontendu Vitest oraz Playwright na fixture: render sekcji,
      etykieta po polsku, atrybucja/licencja, wariant „oczekuje na zgodę”,
      axe bez naruszeń i brak poziomego overflow na wymaganych szerokościach.

### 6. Deploy

- [ ] Sekrety tylko w Coolify (`api_key_env` w katalogu wskazuje nazwę
      zmiennej; wartość jest wyłącznie w środowisku aplikacji Coolify). Nie
      umieszczaj sekretów w repozytorium, bazie, CI, logach ani `fetch_cache`.
- [ ] Ustaw kontaktowy user agent (np. `LIVE_USER_AGENT` dla live workers lub
      odpowiednik w workerze) zgodny z wymaganiami źródła.
- [ ] Budżet i interwał (`daily_budget`, `refresh_interval_secs`,
      `stale_after_secs`) są zgodne z regulaminem i nie przekraczają limitów
      źródła.
- [ ] Dodaj wpis źródła i workera w `README.md` oraz `deploy/coolify.md`.
- [ ] Zapewnij monitoring świeżości (`source_freshness`/heartbeaty) i audyt
      zmian katalogu (historia zmian w repo i przegląd PR; zmiany
      `source_catalog` przechodzą przez review).
- [ ] Jeśli źródło wymaga nowego worker-app w Coolify, opisz obraz, sekrety,
      brak publicznego portu i kolejność wdrożenia.

### 7. Definition of done

- [ ] `scripts/check-source-catalog.sh` przechodzi lokalnie (`make
      check-source-catalog` lub bezpośrednie uruchomienie), a CI wykonuje krok
      `Check source catalog gates`.
- [ ] Pełne CI jest zielone, w tym testy DB, frontendu i docs.
- [ ] PR zawiera link do zapisanej zgody lub regulaminu/termów oraz
      potwierdzenie `license_status` i `privacy_review`.
- [ ] Wdrożenie jest manualne, zgodne z `deploy/coolify.md`, a smoke po
      wdrożeniu potwierdza gating, atrybucję, świeżość i brak `raw`.
