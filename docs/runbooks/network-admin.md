# Administracja danymi sieciowymi — konflikty, kuracya, audyt i eksport

Ten runbook opisuje konsolę `/admin/network` i API `/api/admin/network/*`
(aliasy `/api/v1/admin/network/*`): przegląd jakości/świeżości źródeł,
historię importów, wykrywanie konfliktów, reguły kuracyjne
(`SUPPRESS`/`MERGE`/`APPROXIMATE`/`DISMISS_CONFLICT`), audyt, kontrolowany
eksport CSV/GeoJSON oraz politykę wrażliwości infrastruktury krytycznej.
Polityka HTTP/cache workerów i CLI:
[`worker-http-cache.md`](worker-http-cache.md) i
[`scripts/tests/check-worker-cache-policy.sh`](../../scripts/tests/check-worker-cache-policy.sh).
Polityka eksportu danych: [`data-export-policy.md`](data-export-policy.md).

## Dostęp, bezpieczeństwo i audyt

- Wszystkie endpointy `/api/admin/network/*` są w routerze admina:
  sesja wymagana (401), rola `admin` wymagana (`require_admin`, inaczej 403),
  `Cache-Control: no-store`. GET nie wymaga CSRF; `POST /curation` i
  `DELETE /curation/{id}` wymagają CSRF (`X-CSRF-Token` = `rf_csrf`).
- Mutacje zapisują **dwa** rodzaje wpisów w `admin_audit_log`: ogólny wiersz
  middleware (metoda/ścieżka) oraz jawny wpis:
  - `NETWORK_CURATION_CREATE` — `target_type='network_curation_rules'`,
    `target_id` = id reguły, bezpieczny `detail` (id/action; bez sekretów/PII),
  - `NETWORK_CURATION_REMOVE` — jak wyżej dla dezaktywacji.
- Reguły kuracyjne (`reason`, `actor_user_id`) są wewnętrzne i **nigdy nie
  wyciekają** do publicznego API, MVT, eksportu ani UI użytkownika. Publiczne
  odpowiedzi nie zawierają też `raw`, kontaktów, e-maili, telefonów, POC,
  notatek, adresów, postcode, IP, sekretów ani dowodu zgody. `reason` jest
  walidowany: po trim 1–500 znaków.
- Tabele `network_watchlist` i `network_curation_rules` mają DML dla
  `rf_api`; pozostałe 20 tabel 0063 jest `SELECT`-only (szczegóły:
  [`deploy/db/README.md`](../../deploy/db/README.md)).

## Kryteria konfliktów

`GET /api/admin/network/conflicts` zwraca deterministyczną listę kandydatów
(max 100) dla aktywnych, gated, widocznych encji; pomija aktywne
`SUPPRESS`/`MERGE` po stronie źródła oraz aktywne `DISMISS_CONFLICT`.
`conflict_key` to deterministyczny hex SHA-256:
`sha256(entity_type|sorted ids|normalized key)`.

| Typ | Kryteria |
| --- | --- |
| `CITY` | ten sam kraj + znormalizowana nazwa **lub** odległość ≤ **10 km** |
| `FACILITY` | ten sam kraj + znormalizowana nazwa **i** miasto **lub** odległość ≤ **200 m** |
| `ROUTE` | znormalizowana nazwa **i** typ trasy |

`normalized key` jest stabilną, znormalizowaną reprezentacją pary (nazwa/
kraj/miasto/typ). Kandydaci zawierają tylko bezpieczne pola encji
(`conflict_key, entity_type, reason, entities[]`), bez raw/PII.

## Reguły kuracyjne

`network_curation_rules`: `action` ∈ `SUPPRESS|MERGE|APPROXIMATE|
DISMISS_CONFLICT`, `entity_type` ∈ `CITY|FACILITY|IXP|OPERATOR|ROUTE|
LANDING|ASN|CONFLICT`, opcjonalne `entity_id`/`target_id`/`conflict_key`
zgodnie z CHECK, `reason` 1–500, `actor_user_id`, `active`, `created_at`,
`updated_at`. Aktywna unikalność:
`(action,entity_type,entity_id,target_id,conflict_key)` z
`NULLS NOT DISTINCT WHERE active` (duplikat aktywnej reguły → **409**
`an active curation rule already exists`).

- **`SUPPRESS`** — ukrywa encję (i jej dzieci/relacje) z publicznego API,
  MVT, analityk, wyszukiwania, ścieżek/odporności, filarów i eksportu; encja
  staje się nieosiągalna (404 dla detalu). Wymaga `entity_id`.
- **`APPROXIMATE`** — ukrywa dokładne współrzędne/geometrię: publiczne JSON
  zwraca `lat/lon = null` i precyzję `CITY`/`UNKNOWN`, bbox wyklucza taką
  encję (brak oracle), eksport null-uje koordynaty/geometrię; w MVT geometria
  jest `NULL` (PostGIS pomija feature — nie fabrykujemy centroidu);
  pochodne lokalizacje IXP z przybliżonego miasta są zerowane. Wymaga
  `entity_id`.
- **`MERGE`** — wskazuje `entity_id` (źródło) → `target_id` (kanoniczny
  cel) tego samego typu, `entity_id != target_id`. **Fan-in jest dozwolony**
  (wiele duplikatów może wskazywać ten sam cel), ale łańcuchy, cykle i
  ponowne użycie źródła/celu jako źródła są odrzucane **409** (blokada
  transakcyjna per typ encji). Semantyka jest **single-hop**: jedna reguła
  źródło→cel, bez wielopoziomowego rozwiązywania. Publiczne API, wyszukiwanie,
  filtry, liczniki, MVT i eksport rozwiązują źródło do celu (dzieci źródła
  dziedziczą widoczność/cel); źródło jest ukryte jako osobny wiersz.
- **`DISMISS_CONFLICT`** — wyłącznie `conflict_key` (bez `entity_id`/
  `target_id`); usuwa kandydata z listy konfliktów do czasu dezaktywacji
  reguły.
- Usunięcie (`DELETE /curation/{id}`) to **soft-deaktywacja** (`active=false`)
  i zwraca zaktualizowaną regułę; brak/nieaktywna → 404. `GET /rules` zwraca
  tylko aktywne reguły, sort `created_at DESC, id DESC`. Reguły są stosowane
  spójnie w: `/network` listach/detalach/filtrach, `/api/v1/analytics/network*`
  (w tym backbone/routing/bandwidth/outages/coverage/facility-depth), grafie
  ścieżek/odporności, MVT (w tym nowe warstwy), eksportach i projekcji
  ulubionych (ukryta/niegated encja ma `available=false`).

## Endpointy admina

| Metoda | Ścieżka | Zakres |
| --- | --- | --- |
| `GET` | `/api/admin/network/overview` | `{generated_at, sources[], import_runs_recent[], conflicts_count, rules_count}`. `sources[]`: health/freshness zgodny z `/network/sources` (FRESH/STALE/UNKNOWN, `age_seconds`, record counts, license/attribution/terms, enabled/consent/data_available), bez sekretów/dowodu zgody/api_key_env. |
| `GET` | `/api/admin/network/import-runs` | Ostatnie przebiegi `network_import_runs`, filtry `source`, `status` (`RUNNING|SUCCEEDED|FAILED`), `limit` 1–200 (domyślnie 50), `offset`; sort najnowsze najpierw. `error` sanityzowany (URL/e-mail/sekret/token/password/bearer → `[redacted]`, ≤500 znaków; puste pomijane). |
| `GET` | `/api/admin/network/conflicts` | Tablica kandydatów `{conflict_key,entity_type,reason,entities[]}` (max 100), deterministycznie sortowana. |
| `GET` | `/api/admin/network/rules` | Tablica aktywnych `NetworkCurationRule`, sort `created_at DESC, id DESC` (bieżący UI używa do panelu Reguły). |
| `POST` | `/api/admin/network/curation` | Body `{action,entity_type,entity_id?,target_id?,conflict_key?,reason}`. Waliduje akcję/typ/id dodatnie, istnienie aktywnej encji/celu w tej samej tabeli, brak self-merge, niezgodność pól akcji, unikalność aktywną i reguły MERGE (fan-in tak, łańcuchy/cykle/source reuse 409). Sukces: **201** reguła; błąd walidacji 400; duplikat 409. Zapisuje audyt `NETWORK_CURATION_CREATE`. |
| `DELETE` | `/api/admin/network/curation/{id}` | Soft-deaktywacja reguły; **200** z regułą lub **404**; audyt `NETWORK_CURATION_REMOVE`. |
| `GET` | `/api/admin/network/export` | Query `dataset=routes|landings|facilities|ixps|operators|coverage`, `format=csv|geojson`, opcjonalnie `source`, `country`. Tylko aktywne, gated, skuratorowane bezpieczne pola (bez raw/IP/UUID/kontaktów/PII). Limit **100 000** wierszy — powyżej **400** `export_too_large`. |

### Eksport — format i nagłówki

- **CSV:** RFC 4180 (cytowanie pól z przecinkiem/cytatem/nową linią),
  `Content-Disposition: attachment; filename="rf-network-<dataset>-<YYYYMMDD>.csv"`,
  nagłówki metadanych (URL-encoded ASCII, tekst także neutralizowany):
  - `X-RF-Network-License`
  - `X-RF-Network-Attribution`
  - `X-RF-Network-Sources`
  - `X-RF-Network-Terms-Url`
  
  **Neutralizacja formuł:** komórki tekstowe (i tekstowe nagłówki metadanych)
  zaczynające się od `=`, `+`, `-`, `@` dostają wiodący apostrof (`'`), aby
  zapobiec wstrzyknięciu formuł w arkuszu; prawdziwe pola liczbowe JSON
  (w tym ujemne `lon`) pozostają liczbami bez apostrofu.
- **GeoJSON:** `FeatureCollection` z
  `metadata {generated_at,dataset,source_keys,license,attribution,terms_url,notices,counts{rows,total,by_source}}`;
  geometrie z `location_precision` dla `landings`/`facilities`/`ixps`/
  `coverage`; `routes` i `operators` mają `geometry: null` (FeatureCollection
  tabelaryczny); przybliżone/skuratorowane geometrie są null-owane zgodnie z
  `APPROXIMATE`. Nazwa pliku
  `rf-network-<dataset>-<YYYYMMDD>.geojson`. Bez zmian w danych źródłowych.
- `Content-Disposition` nazwa `<YYYYMMDD>` w UTC; odpowiedź `no-store`.
- Eksport nie zawiera reguł kuracyjnych, `reason`, aktora, `consent_*`, raw
  ani PII.

## UI `/admin/network`

Lazy strona pod `RequireAdmin` (zwykły użytkownik widzi brak dostępu i nie
wykonuje zapytań admina). Nawigacja admina: **Dane sieci** → `/admin/network`.
Zakładki URL `?tab=sources|imports|conflicts|rules|export` (`sources` domyślna,
pomijana w URL; filtry w Importach są lokalne):

1. **Źródła i świeżość** — KPI (konflikty/reguły/źródła), tabela świeżości z
   badge FRESH/STALE/UNKNOWN i progress (`aria-valuenow`), statusy
   enabled/license/consent/data, record counts, bezpieczne linki terms,
   licencja/atrybucja/noty, błąd/retry/empty.
2. **Importy** — ostatnie przebiegi, filtry source/status (`RUNNING`/
   `SUCCEEDED`/`FAILED`), reset, paginacja, bezpieczne kolumny, skrócony
   SHA/błąd.
3. **Konflikty** — karty kandydatów (max 100), bezpieczne pola encji, dialog
   akcji MERGE/SUPPRESS/APPROXIMATE/DISMISS, wybór encji/źródła/celu,
   walidacja `reason` 1–500, **ostrzeżenie o infrastrukturze krytycznej i
   checkbox potwierdzenia** dla SUPPRESS/APPROXIMATE, blokada submit przy
   błędach/ładowaniu, polskie komunikaty 409/403.
4. **Reguły** — tabela aktywnych reguł, dezaktywacja z potwierdzeniem,
   stany ładowania/błędu i odświeżanie list/overview/conflicts.
5. **Eksport** — formularz dataset/format/source/country z walidacją,
   informacja o licencji/atrybucji/polityce wrażliwości, pobranie pliku
   (Content-Disposition lub fallback `rf-network-<dataset>-<YYYYMMDD>.<ext>`),
   mapowanie polskiego błędu `export_too_large`.

Brak renderowania raw/PII; reasons są przycinane i nigdy nie pojawiają się
poza adminem. Axe/overflow 360–1440 i testy fixture/e2e admina są częścią CI.

## Polityka wrażliwości infrastruktury krytycznej

- Nie publikujemy prywatnych ani niepublicznych dokładnych lokalizacji
  obiektów infrastruktury krytycznej. Domyślnie dopuszczalne są wyłącznie
  lokalizacje publiczne/źródłowe, miejskie (`CITY`/`UNKNOWN`) lub jawne
  przybliżenia; brak dokładnych współrzędnych nigdy nie jest uzupełniany
  centroidem.
- **SUPPRESS** całkowicie wyłącza obiekt z widoku publicznego; **APPROXIMATE**
  usuwa dokładne współrzędne/geometrię z JSON/MVT/eksportu (i wyklucza z bbox).
  Obie akcje wymagają `reason` i jawnego potwierdzenia przeglądu w UI.
- Bramy satelitarne, cloud/CDN PoP i obiekty wrażliwe przechodzą przegląd
  wrażliwości przed publikacją; źródła powiązane (`ITU_SNS`,
  `CLOUD_CDN_POPS`, `FACILITY_ENERGY_PUBLIC`) pozostają `pending+disabled`
  z `consent_required=true` do czasu zgody i przeglądu.
- Eksporty i mapy zachowują atrybucję/licencję/terms; brak `raw`/kontaktów/
  adresów/postcode/IP/UUID w API, MVT, eksporcie i bazie.

## Ulubione (favorites) i zapisane widoki

- Backend `/api/v1/favorites` (oraz `/api/v1/me/favorites`) obsługuje sześć
  typów sieciowych: `NETWORK_CITY`, `NETWORK_ROUTE`, `NETWORK_IXP`,
  `NETWORK_ASN`, `NETWORK_LANDING`, `NETWORK_FACILITY`. Klucze to dodatnie
  decimal id tabel (`network_cities.id`, `network_routes.id`,
  `network_ixps.id`, `network_asns.id`, `network_landing_points.id`,
  `network_facilities.id`), wymagana aktywna encja przechodząca kuracyę/
  bramkę (w przeciwnym razie `available=false` z nullem etykiety/podtytułu).
- UI ma przełączniki ulubionych w listach/detalach (miasto, trasa, obiekt,
  ASN, IXP, punkt lądowania) oraz grupy na `/favorites`: Miasta, Trasy, IXP,
  ASN, Punkty lądowania, Obiekty sieci. Linki: miasto `?tab=cities&city=`,
  trasa `?tab=routes&route=`, obiekt `?tab=facilities&facility=`, IXP
  `?tab=ixps`, landing `?tab=landings`; **ASN** używa podtytułu
  `AS<number>` (projekcja backendu zachowuje numer ASN w `subtitle`) i linkuje
  do `/network?tab=routing&asn=<number>`; bez rozpoznanego podtytułu link
  prowadzi do `/network?tab=routing` (T24 — nie linkuj surowego
  `network_asns.id` jako numeru ASN).
- Zapisane widoki mapy (`saved_map_views`) i domyślny widok mapy akceptują
  16 kluczy, w tym nowe Wave 7: `coverageMetric`, `pathFrom`, `pathTo`,
  `pathMaxHops` (alias `pathMinHops` akceptowany i kanonikalizowany),
  `pathIndex`. `coverageMetric` walidowany do `gigabit|ftth|5g|fwa`
  (pusty = brak); nowe warstwy `fiber-routes`, `submarine-cables`,
  `submarine-landings`, `network-performance`, `network-coverage`,
  `network-asn-presence`, `network-outage-events`, `path-highlight` są
  zapisywane/odtwarzane. Eksport PNG mapy (`Eksport mapy (PNG)`,
  `rf-map-YYYYMMDD.png`) używa `preserveDrawingBuffer: true`, dołącza
  aktywne atrybucje w stopce i wyświetla notę/disclaimer przed pobraniem.

## Znane ograniczenia (zaakceptowane)

- Wykrywanie kandydatów konfliktów używa self-joinów O(n²) po aktywnych gated
  wierszach; `overview.conflicts_count` nie jest obcinany do limitu 100 pozycji
  listy `/conflicts` (lista zwraca maksymalnie 100 kandydatów).
- Stały kontrakt `NetworkCitySummary` nie zawiera osobnego pola precyzji
  lokalizacji, więc odpowiedź listy/szczegółu miasta nie niesie znacznika
  przybliżenia; reguła `APPROXIMATE` nadal zeruje dokładne współrzędne/geometrię
  i wyklucza taką encję z bbox.
- `SOURCE_HEALTH_SQL` pozostaje świadomie powtórzony między modułem admina a
  warstwą DB, a duży moduł DB nie został scalony (ograniczenie ryzyka regresji).
- Historia i trendy (`/changes`, `/trends`) nie stosują reguł kuracyjnych —
  szczegóły w [`network-history.md`](network-history.md).

## Testy i weryfikacja

```bash
(cd backend && sqlx migrate run)
./scripts/bootstrap-db-roles.sh && ./scripts/check-db-roles.sh
./scripts/check-source-catalog.sh

set -a; . ./.env; set +a
(cd backend && cargo test -p api-server --test network_curation_schema --test network_curation_api --test network_export_api -- --ignored)
(cd backend && cargo test -p api-server --test admin_audit --test me -- --ignored)
(cd backend && cargo test -p api-server --test network_routing_api --test network_bandwidth_api --test network_outages_api --test network_enrichment_tiles -- --ignored)
./scripts/tests/check-worker-cache-policy.sh
```

Frontend: `npx vitest run src/features/admin/network src/features/favorites`
oraz `npx playwright test e2e/app/network-admin.spec.ts` (admin vs zwykły
użytkownik, axe/overflow 360, eksport, konflikty, reguły). Offline CLI i
workery pozostają objęte polityką [`worker-http-cache.md`](worker-http-cache.md)
i allowlistą skryptu `scripts/tests/check-worker-cache-policy.sh`.
