# Logiczna warstwa BGP — ASN, prefiksy, peering i import RouteViews

Ten runbook opisuje logiczną warstwę routingu Wave 7: tabele `network_asns`,
`network_prefixes`, `network_peering_edges`, `network_routing_observations`,
API `/api/infra/v1/network/asns|prefixes|peering` i
`/api/v1/analytics/network/routing`, offline CLI `network-routing-import`,
MVT `network_asn_presence` oraz statusy warunkowych źródeł routingu. Warstwa
jest **logiczna** — nie jest fizyczną mapą tras ani pomiarem pojemności.
Polityka HTTP/cache: [`worker-http-cache.md`](worker-http-cache.md).
Macierz źródeł: [`network-source-outreach.md`](network-source-outreach.md).

## Zakres i granice

- Źródłem rdzenia jest **`ROUTEVIEWS`** (`approved+enabled`): CC BY 4.0,
  University of Oregon, atrybucja `RouteViews (University of Oregon)` / link
  `https://www.routeviews.org/routeviews/` (DOI 10.7264/1y7v-2d90),
  import wyłącznie offline po konwersji MRT → CSV/JSON.
- **Brak parsera MRT w runtime.** Rust przyjmuje tylko kanoniczne CSV/JSON po
  konwersji narzędziem zewnętrznym (`bgpdump` lub `bgpkit-parser`/`bgpkit`)
  wykonywanej offline poza repozytorium i CI. Nie dodawaj zależności MRT.
- Źródła warunkowe `RIPE_RIS`, `RIPESTAT`, `RPKI_RIPE`, `CAIDA_AS_RANK`,
  `CAIDA_ITDK`, `BGP_TOOLS`, `TOPOLOGY_ZOO` mają seedy **`pending+disabled`**
  (nie są odrzucone) — bez danych, workerów i importów w W7. Po weryfikacji
  T&C/konta/AUA/zgody (i `consent_reference`/`consent_date`, gdzie
  `consent_required=true`) mogą zostać włączone przez PR; RouteViews pozostaje
  źródłem rdzenia.
- **Brak `peer_ip`, `next_hop`, `as_path` w publicznym API, `raw` w DB/API**
  ani kontaktów/adresów IP. `network_routing_observations` przechowuje
  allowlistowany `as_path` (0–64 ASN-ów) do walidacji, ale API go nie zwraca.
- `rpki_status` w core pozostaje **`UNKNOWN`** (`VALID`/`INVALID`/`UNKNOWN`
  są dozwolonymi wartościami filtra, ale brak aktywnego źródła RPKI).
  `RPKI_RIPE` służy wyłącznie lokalnej/offline walidacji badawczej po T&C,
  bez publicznego API/MVT/redystrybucji.
- Wszystkie endpointy są chronione sesją, **current-only** (`as_of` → `400`
  `as_of is not supported for current data`), source-gated
  (`enabled AND license_status='approved'`, plus zgoda gdy wymagana),
  `Cache-Control: no-store`. MVT `network_asn_presence` pokazuje tylko
  obecność logiczną ASN w mieście — bez rysowania krawędzi BGP — i ma
  widoczną notę „logiczna topologia BGP ≠ fizyczna trasa”.
- Nie modyfikuje `network_sites`, `stations`, `external_sites`, tras ani
  pokrycia. Brak `raw`/PII.

## Źródła i warunki

| Źródło | Status | Licencja / warunki / atrybucja | Dostęp i działanie |
| --- | --- | --- | --- |
| `ROUTEVIEWS` | `approved+enabled`, `consent_required=false` | **CC BY 4.0**, University of Oregon; atrybucja `RouteViews (University of Oregon)`; `https://www.routeviews.org/routeviews/` | Oficjalne archiwum MRT/RV `https://archive.routeviews.org/`; offline konwersja `bgpdump`/`bgpkit` → CSV/JSON → `network-routing-import`. Cache `network-routing-import` jest offline (allowlista). |
| `RIPE_RIS` | `pending+disabled`, `consent_required=false` | RIPE Data Repository T&C: Art. 3.1 scientific research/network operation, 3.2 no redistribution, 3.3 no repackaging/compiling/redistribution bez pisemnej zgody, 3.6 attribution, 3.8 inform NCC; konto/T&C RIPE NCC Access; `https://www.ripe.net/about-us/legal/ripe-data-repository-terms-and-conditions` | RIS MRT `https://data.ris.ripe.net/`, RIS Live `https://ris-live.ripe.net/manual/` (opcjonalnie `?client=`). Po akceptacji T&C/konta tylko lokalne/offline badania/agregaty, bez publicznego bulk/redystrybucji. Nie importuj do publicznego core. |
| `RIPESTAT` | `pending+disabled`, `consent_required=false` | RIPEstat T&C: Art. 3.1 research/analysis/monitoring/debugging dozwolone; 3.2 przy publikacji badań e-mail **`stat@ripe.net`** + atrybucja; 3.3 zakaz re-packagingu/kompilowania/redystrybucji; komercja tylko pisemnie; `https://www.ripe.net/about-us/legal/ripestat-service-terms-and-conditions`, `https://stat.ripe.net/docs/` | Rejestracja `sourceapp`/limit przy >1000 req/dzień; tylko lokalne/offline zapytania i agregaty badawcze, bez publicznego bulk. |
| `RPKI_RIPE` | `pending+disabled`, `consent_required=false` | RIPE NCC Certification Repository/Publish-in-Parent T&C (2025-11-13): Art. 3.1 walidacja/scientific research, 3.2 inne/komercyjne/marketing forbidden, 6.1 RIPE IP pisemnie; brak redystrybucji; `https://rpki.ripe.net/`, `https://ftp.ripe.net/rpki/`, T&C `https://www.ripe.net/manage-ips-and-asns/resource-management/rpki/legal/ripe-ncc-certification-repository-terms-and-conditions/` | Po akceptacji T&C i przeglądzie prawnym tylko lokalna/offline walidacja badawcza; `rpki_status` w core/API pozostaje `UNKNOWN`; bez publicznego API/MVT/redystrybucji. |
| `CAIDA_AS_RANK` | `pending+disabled`, `consent_required=true` | CAIDA Public-AUA/Master AUA: non-profit research/education, **zakaz dystrybucji/transferu poza instytucję**, cite/report/expunge; `https://www.caida.org/about/legal/aua/`, `https://catalog.caida.org/dataset/as_rank` | Rejestracja/akceptacja AUA + `consent_reference`/`consent_date`; po zgodzie tylko wewnętrzne wyniki badawcze, bez redystrybucji/API publicznego/raw. |
| `CAIDA_ITDK` | `pending+disabled`, `consent_required=true` | CAIDA AUA + nowsze ITDK restricted/access request; `https://catalog.caida.org/dataset/ark_itdk` | Wniosek o dostęp + AUA + dowód zgody; tylko wewnętrzne badanie/historyczne, bez redystrybucji/raw. |
| `BGP_TOOLS` | `pending+disabled`, `consent_required=false` | Brak formalnej otwartej licencji; darmowe API/bulk pod ToS, wymagany identyfikujący User-Agent i credit, zakaz scrapingu HTML/cache/redystrybucji/resale; `https://bgp.tools/kb/api` | Po akceptacji ToS/UA/credit i przeglądzie prawnym tylko offline/agregaty badawcze; RouteViews pozostaje rdzeniem. |
| `TOPOLOGY_ZOO` | `pending+disabled`, `consent_required=false` | Licencja per zbiór do weryfikacji; dane historyczne; `http://www.topology-zoo.org/` | Po weryfikacji licencji tylko porównanie historyczne/badawcze; nie bieżąca warstwa; bez importu w W7. |

`PEERINGDB` (AUP research/non-commercial) nie jest źródłem routingu — służy
wyłącznie obecności IXP/operatorów; pojawia się w `sources`/`freshness`
analytics routingu tylko jako zależność obecności IXP. Wszystkie źródła
warunkowe mają `enabled=false`, zero danych i nie mają workerów ani aplikacji
Coolify.

## Kanoniczne formaty importu

CLI `network-routing-import` czyta wyłącznie lokalne pliki; nie wykonuje
HTTP i nie parsuje MRT. Nieznane pola JSON/CSV są ignorowane, ale kolumny
`peer_ip`, `next_hop`, `raw` w CSV (case-insensitive) odrzucają cały plik
błędem `forbidden_field`. Wartości z odrzuconych wierszy nie trafiają do
błędów ani audytu.

```text
network-routing-import --source ROUTEVIEWS|RIPE_RIS|RIPESTAT \
  --format csv|json --file <PATH> [--edges-file <PATH>] \
  --dataset-name <NAME> [--dataset-version <V>] [--dry-run]
```

- `--edges-file` jest dozwolony tylko z `--format csv`; hash audytu to
  `sha256(primary)` dla JSON lub `sha256(primary || 0x00 || edges)` dla CSV z
  edges (dla CSV bez edges bez separatora).
- CLI wymaga `DATABASE_URL` (owner/CLI; API ma tylko `SELECT`). `--dry-run`
  nadal łączy się z katalogiem i sprawdza źródło (brak źródła = błąd), ale
  pozwala istniejącym źródłom `pending`/`disabled` na walidację bez zapisów i
  bez audytu `FAILED` przy błędach parsowania.
- Poza dry-run źródło musi być `approved+enabled` i mieć kompletną zgodę gdy
  `consent_required=true`; inaczej exit 1 i
  `source gate blocked: <KEY>` (zero zapisów). Błąd walidacji poza dry-run
  zapisuje `FAILED` w `network_import_runs` z sha256 i zredagowanym błędem
  (bez URL/e-maili/sekretów/wartości pól).
- Zapis jest jedną transakcją: `network_import_runs` (`import_kind='ROUTING'`,
  `dataset_name`/`dataset_version`, `file_sha256`, `record_counts
  {asns,observations,edges}`) → `network_asns`, `network_prefixes`,
  `network_peering_edges`, `network_routing_observations` →
  `SUCCEEDED`. Błąd wycofuje transakcję (w tym `RUNNING`).
- Soft-delete: `active=false` wyłącznie dla wierszy własnego źródła z
  `fetched_at < watermark` (monotoniczny watermark `GREATEST(now(), max
  fetched_at) + 1 µs`); nie rusza innych źródeł ani tabel. Nazwa ASN fallback
  `AS<asn>` nie nadpisuje istniejącej nazwy kuratorowanej; `network_operators`
  z pasującym `asn` jest linkowany, nigdy nie wymyśla marek.
- **API biblioteczne i hash źródła:**
  `worker_runtime::network_routing::import_routing(pool, options, batch)`
  zachowuje oryginalny podpis dla `dry_run` (walidacja/parse-batch bez zapisu;
  nie wymaga bajtów źródłowych).
  Dla zapisu (`dry_run=false`) odmawia błędem `source bytes required: use
  import_routing_with_source_bytes` — zapis biblioteczny wymaga jawnych
  bajtów źródłowych przez `import_routing_with_source_bytes(pool, options,
  batch, primary_bytes, edges_bytes)` lub `import_routing_with_bytes` dla
  pojedynczego pliku, dzięki czemu `network_import_runs.file_sha256` zawsze
  jest hashem dokładnych bajtów wejściowych. Nie ma globalnej kolejki
  pending-hash ani fallbacku hasha serializowanego batcha. CLI
  `network-routing-import` czyta dokładne bajty `--file`/`--edges-file` i
  przekazuje je do zapisu (także do audytu `FAILED` przy błędzie
  walidacji/parsowania).

**CSV obserwacji** (`--file`):

```csv
collector,peer_asn,prefix,origin_asn,as_path,observed_at
rrc00,64500,198.51.100.0/24,64500,64500 64501,2026-12-18T00:00:00Z
```

Kolumny: `collector` (`^[A-Za-z0-9_.-]{1,32}$`), `peer_asn` (1..4294967295),
`prefix` (kanoniczny CIDR IPv4/IPv6, host-bity maskowane), `origin_asn`
(opcjonalny; 1..4294967295), `as_path` (0–64 poprawnych ASN-ów; puste
dozwolone), `observed_at` (RFC3339).

**CSV krawędzi** (`--edges-file`):

```csv
from_asn,to_asn,relationship,collectors_count,observed_at
64500,64501,UPSTREAM,5,2026-12-18
```

`relationship` ∈ `UPSTREAM|DOWNSTREAM|PEER|UNKNOWN`, `collectors_count >= 1`,
`from_asn != to_asn`, data lub RFC3339.

**JSON** (`--format json`):

```json
{
  "asns": [{"asn": 64500, "name": "Synthetic Network", "country_code": "PL"}],
  "observations": [
    {"collector": "rrc00", "peer_asn": 64500, "prefix": "198.51.100.0/24",
     "origin_asn": 64500, "as_path": [64500, 64501], "observed_at": "2026-12-18T00:00:00Z"}
  ],
  "edges": [
    {"from_asn": 64500, "to_asn": 64501, "relationship": "UPSTREAM",
     "collectors_count": 5, "observed_at": "2026-12-18"}
  ]
}
```

`observations` i `edges` są wymaganymi tablicami (mogą być puste); `asns`
jest opcjonalne. `as_path` w JSON to tablica liczb całkowitych. Wszystkie
przykłady są syntetyczne (dokumentacyjne prefiksy TEST-NET).

## Konwersja RouteViews MRT offline (poza runtime)

Nie uruchamiaj konwersji w CI ani w aplikacji. Na hoście operatorskim pobierz
oficjalny plik MRT/RV (np. `bview`/`updates` z `archive.routeviews.org`) i
przekonwertuj lokalnie do CSV/JSON, np.:

```bash
# Przykład ilustracyjny: bgpdump -m wypisuje rekordy potokowo;
# mapowanie pól wykonaj własnym skryptem offline (poza repo/CI).
bgpdump -m -M rib.20261218.0000.bz2 > /tmp/rv.pipe
python3 offline_convert_routeviews.py /tmp/rv.pipe > /tmp/routeviews_observations.csv
```

```bash
# Alternatywnie bgpkit-parser (Rust CLI) może wyeksportować rekordy do
# JSON/CSV; wybierz wyłącznie ASN, prefix, AS_PATH, collector i czas.
bgpkit-parser --format json rib.20261218.0000.bz2 > /tmp/rv.json
```

Następnie zredukuj do kontraktu CSV/JSON powyżej (bez `peer_ip`,
`next_hop`, surowego MRT/raw) i zaimportuj:

```bash
DATABASE_URL="$OWNER_DATABASE_URL" \
  network-routing-import --source ROUTEVIEWS --format csv \
  --file /tmp/routeviews_observations.csv \
  --edges-file /tmp/routeviews_edges.csv \
  --dataset-name routeviews-2026-12-18 --dataset-version 2026-12-18 --dry-run

# Po poprawnym dry-run usuń --dry-run (owner/CLI, source approved+enabled)
```

Binarka `network-routing-import` nie jest w obrazie `worker-runtime`; uruchom
ją z checkoutu (`(cd backend && cargo run -p worker-runtime --bin network-routing-import --
…)`) lub zbuduj i skopiuj do jednorazowego zadania z owner `DATABASE_URL`.
Importy dla `RIPE_RIS`/`RIPESTAT` działają tym samym CLI wyłącznie po
przyszłym włączeniu źródła i zgodnie z T&C (lokalne/offline badania, brak
publicznej redystrybucji).

## API, analityka i MVT

Wszystkie ścieżki poniżej są w chronionym routerze (sesja wymagana,
`Cache-Control: no-store`, GET bez CSRF, `as_of` → 400 z komunikatem
`as_of is not supported for current data`). Błędy mają kopertę
`{error:{code,message}}`; brak/wyłączone/oczekujące dane są ukryte.

| Metoda | Ścieżka | Zakres i parametry |
| --- | --- | --- |
| `GET` | `/api/infra/v1/network/asns` | Strona `NetworkRoutingPage<NetworkAsnSummary>` (`items,total,limit,offset,logical_notice`). Filtry: `country` (ISO2), `q` (≤120, nazwa lub `AS<asn>`), `has_ixp`, `has_prefix` (bool), `relationship` (`UPSTREAM|DOWNSTREAM|PEER|UNKNOWN`), `limit` (1–200, domyślnie 50), `offset`. Sort `asn ASC`. Pola: `id,asn,name,country_code,operator_id,operator_name,ixp_count,city_count,prefix_count_v4,prefix_count_v6,prefix_count_invalid_rpki,sources,observed_at`. |
| `GET` | `/api/infra/v1/network/asns/{asn}` | `NetworkAsnDetail`: `asn`, `prefixes` (max 100), `edges` (max 100, bez `as_path`), `ixps` (max 50: `ix_name,city_name,country_code,location_precision`), `logical_notice`. 400 dla niepoprawnego/zakresu ASN, 404 dla brakującego/nieaktywnego/zgated. |
| `GET` | `/api/infra/v1/network/prefixes` | Strona prefiksów (`prefix,af,origin_asn,origin_name,country_code,rpki_status,observed_at,source_key`). Filtry: `prefix` (CIDR lub adres kanoniczowany; iniekcja/niepoprawny → 400), `origin_asn`, `country` (ISO2 z gated ASN), `rpki_status`, `limit`, `offset`. Sort `prefix ASC, origin_asn ASC NULLS LAST` + tie-break. |
| `GET` | `/api/infra/v1/network/peering` | Strona krawędzi (`from_asn,from_name,to_asn,to_name,relationship,collectors_count,observed_at,source_key`). Filtry: `asn` (dowolna strona), `relationship`, `limit`, `offset`. Sort `collectors_count DESC, from_asn, to_asn`. Bez `as_path`/IP/next-hop. |
| `GET` | `/api/v1/analytics/network/routing` | `NetworkRoutingAnalyticsResponse {generated_at,gated,logical_notice,totals,by_country,by_relationship,by_source,freshness}`; filtr `country`. `totals`: `asns,prefixes_v4,prefixes_v6,edges,peering_edges,observations,collectors` (`edges` = distinct directed pary, `peering_edges` = wiersze krawędzi, `collectors` = distinct kolektory). `by_country` top 30 i `by_relationship` liczą distinct pary; `by_source`/`freshness` mają 8 źródeł routingu: `ROUTEVIEWS,RIPE_RIS,RIPESTAT,RPKI_RIPE,CAIDA_AS_RANK,CAIDA_ITDK,BGP_TOOLS,TOPOLOGY_ZOO`. |

Liczniki routingu: `by_source.edges` zlicza **każdy gated aktywny wiersz
krawędzi** danego źródła — w tym duplikaty tej samej pary/relacji/obserwacji —
więc może być większy niż liczba unikalnych par i niż `totals.edges`.
`totals.edges`, `by_relationship.edges` i `by_country.edges` liczą distinct
uporządkowane pary ASN (`from_asn_id,to_asn_id`); `totals.peering_edges` to
liczba gated aktywnych wierszy krawędzi. Suma `by_relationship.edges` może
przekroczyć `totals.edges`, gdy jedna para ma wiele relacji (np. `UPSTREAM` i
`PEER`). Filtr `country` zawęża liczniki, ale `freshness` pozostaje pełną
listą 8 źródeł.

`logical_notice` (lista/szczegół/analityka) brzmi:
`Logiczna topologia BGP — nie oznacza fizycznego przebiegu trasy ani
pojemności łącza.` UI zakładki **ASN i routing** pokazuje dodatkowo
`ROUTING_PENDING_NOTE` (RIPE RIS/RIPEstat oczekują na weryfikację warunków)
oraz `RPKI_STATUS_NOTE` (brak aktywnego źródła RPKI — statusy domyślnie
„Nieznany”, bez walidacji).

**MVT `network_asn_presence`**:
`GET /api/v1/map/tiles/network_asn_presence/{z}/{x}/{y}.mvt` — current-only,
minzoom 4, limit 2000, punkt miasta, source-gated łącznie z operatorem,
członkostwem/IXP i miastem. Properties: `asn,name,country_code,city_id,
city_name,ixp_count,prefix_count,prefix_count_kind,location_precision`
(zawsze `CITY` dla obecności w mieście). `prefix_count` preferuje obserwowane
gated prefiksy (`prefix_count_kind='OBSERVED'`), w przeciwnym razie
deklarowane `info_prefixes4+info_prefixes6` (`DECLARED`), a przy braku obu
jest pominięty (nigdy 0). Warstwa nie rysuje krawędzi BGP; popup/legenda mają
notę „Obecność logiczna ASN — nie fizyczna trasa” i
„Brak danych ≠ brak zjawiska”. `category`/`source` i `as_of` → 400.

**Historia i watchlista:** kanoniczne klucze watchlisty `ASN` to decimal
`network_asns.id` (nie numer ASN); szczegóły, zmiany i trendy:
[`network-history.md`](network-history.md). MVT/API routingu podlegają
regułom kuracyjnym (`SUPPRESS`/`MERGE`/`APPROXIMATE`) — patrz
[`network-admin.md`](network-admin.md).

## Testy i weryfikacja

```bash
(cd backend && sqlx migrate run)
./scripts/bootstrap-db-roles.sh && ./scripts/check-db-roles.sh
./scripts/check-source-catalog.sh

(cd backend && cargo test -p worker-runtime --bin network-routing-import --test network_routing_import)
set -a; . ./.env; set +a
(cd backend && cargo test -p worker-runtime --test network_routing_import -- --ignored --test-threads=1)
(cd backend && cargo test -p api-server --test network_routing_schema --test network_routing_api --test network_routing_gate -- --ignored)
(cd backend && cargo test -p api-server --test network_enrichment_tiles -- --ignored)
./scripts/tests/check-worker-cache-policy.sh
```

Testy używają wyłącznie syntetycznych ASN/prefiksów TEST-NET i nie wykonują
HTTP. CLI/worker nie loguje `peer_ip`/`next_hop`/`raw`. W razie
`source gate blocked: <KEY>` sprawdź `source_catalog` (status, `enabled`,
`consent_required`, `consent_reference`, `consent_date`). Nie omijaj bramki w
kodzie i nie dodawaj danych źródłowych do repozytorium.
