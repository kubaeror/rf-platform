# Dziennik audytu admina

Dziennik audytu admina rejestruje każdą zmianę wykonaną przez administratora
przez API administracyjne. Tabela `admin_audit_log` (migracja `0052`) jest
tylko dopisywana (append-only), a odczyt odbywa się wyłącznie przez
administracyjny endpoint `GET /api/v1/admin/audit`.

## Zakres

Middleware audytu jest zamontowany na routerze administracyjnym, po
`require_auth` i `require_csrf`, ale na zewnątrz `require_admin`, dzięki czemu
obejmuje zarówno udane operacje, jak i odmowy `403` z guardu admina:

- zapisywane są wyłącznie metody `POST`, `PUT`, `PATCH` i `DELETE` na
  ścieżkach `/api/v1/admin/...`; `GET`, `HEAD` i `OPTIONS` nie tworzą wpisów;
- brak sesji (`401` z `require_auth`) nie jest zapisywany, bo żaden aktor nie
  jest uwierzytelniony;
- wynik: `2xx`/`3xx` → `SUCCESS`, `401`/`403` → `DENIED`, pozostałe → `ERROR`;
- `action` to `METODA + " " + znormalizowana ścieżka`: segmenty UUID, liczbowe,
  `uke:...` i `cell:...` są zastępowane przez `:id`, a wynik jest ograniczony
  do 120 znaków (np. `PATCH /api/v1/admin/users/:id`);
- `target_type` to pierwszy segment po `/api/v1/admin/` (np. `users`,
  `sources`, `manual-imports`, `web-sdrs`, `bts`, `audit`);
- `target_id` to ostatni segment ścieżki tylko wtedy, gdy wygląda na
  identyfikator (UUID, same cyfry, `uke:...` lub `cell:...`); w przeciwnym
  razie jest `NULL`;
- `source_ip` pochodzi z zaufanego proxy: ostatni niepusty wpis
  `X-Forwarded-For`, a bez niego adres połączenia (`ConnectInfo`); brak obu
  daje `NULL`. Pierwsze hops `X-Forwarded-For` są kontrolowane przez klienta i
  nigdy nie są używane.

### Bezpieczeństwo `detail`

`detail` jest zawsze obiektem JSON i zawiera wyłącznie dwa klucze:

```json
{"method": "PATCH", "path": "/api/v1/admin/sources/RRL"}
```

Do dziennika nigdy nie trafiają: query string, body żądania, nagłówki, cookie,
CSRF, `Authorization`, hasła, tokeny ani inne sekrety. Ścieżka w `detail` to
surowe `uri().path()` bez query stringu. Jeśli nowy endpoint admina przyjmuje
wrażliwe dane, nie wolno ich dopisywać do `detail`; w razie potrzeby trzeba
rozszerzyć allowlistę pól w middleware świadomie i z testem redakcji.

## Schemat i uprawnienia

`admin_audit_log` (migracja `0052_admin_audit_log.sql`) ma kolumny:

| Kolumna | Typ | Uwagi |
| --- | --- | --- |
| `id` | `bigserial` | klucz główny |
| `actor_user_id` | `uuid` | `REFERENCES users(id) ON DELETE SET NULL` |
| `actor_username` | `text NOT NULL` | historyczna etykieta aktora, zachowana po usunięciu konta |
| `action` | `text NOT NULL` | długość 1–120 znaków |
| `target_type` | `text NOT NULL` | pierwszy segment po `/api/v1/admin/` |
| `target_id` | `text` | opcjonalny identyfikator celu |
| `outcome` | `text NOT NULL` | `SUCCESS`, `DENIED` lub `ERROR` |
| `detail` | `jsonb NOT NULL DEFAULT '{}'` | wyłącznie obiekt JSON (`jsonb_typeof = 'object'`) |
| `source_ip` | `inet` | opcjonalny adres klienta |
| `created_at` | `timestamptz NOT NULL DEFAULT now()` | czas wpisu |

Indeksy: `(created_at DESC, id DESC)` dla listy, `(actor_user_id, created_at DESC)`
dla filtru aktora i `(action, created_at DESC)` dla filtru akcji.

Uprawnienia:

- `rf_api`: `SELECT` i `INSERT` na tabeli (nigdy `UPDATE`, `DELETE` ani
  `TRUNCATE`) oraz `USAGE`/`SELECT` na sekwencji `admin_audit_log_id_seq`
  (nigdy `UPDATE`);
- `rf_backup`: `SELECT` na tabeli (dump) i ogólny grant `USAGE`/`SELECT` na
  sekwencjach;
- `rf_watchdog`, `rf_ingestor`, `rf_live`, `rf_maint`, `rf_bts_matcher` oraz
  `PUBLIC`: brak dostępu do tabeli i sekwencji (jawne odmowy).

`scripts/bootstrap-db-roles.sh` sprowadza tę macierz po migracji (w tym
odbiera ogólny grant na sekwencji `admin_audit_log_id_seq` od `PUBLIC` i
pięciu ról runtime), a `scripts/check-db-roles.sh` egzekwuje brak
`UPDATE`/`DELETE`/`TRUNCATE` dla `rf_api`, uprawnienia i odmowy na sekwencji
oraz brak ACL `PUBLIC` na tabeli i sekwencji.

## Kto widzi

`GET /api/v1/admin/audit` wymaga sesji z rolą `admin` (zwykły użytkownik
otrzymuje `403`, brak sesji `401`). Odczyt nie tworzy wpisu audytu.

Parametry zapytania:

- `limit` (domyślnie 50, zakres 1–200) i `offset` (domyślnie 0);
- `action` — dokładna wartość akcji (np. `PATCH /api/v1/admin/users/:id`);
- `actor` — dokładna nazwa użytkownika;
- `from` / `to` — opcjonalne znaczniki czasu RFC3339; filtr jest domknięty
  (`created_at >= from` i `created_at <= to`), a `from > to` zwraca `400`.

Wynik jest stroną `Page<AdminAuditEntry>` sortowaną po `created_at DESC, id DESC`.
Pola wpisu: `id`, `actor_user_id`, `actor_username`, `action`, `target_type`,
`target_id`, `outcome`, `detail`, `source_ip` (string lub `null`) i
`created_at`.

## Retencja

Polityka retencji wynosi **365 dni**. Nie istnieje automatyczny pruner ani
uprawnienie `DELETE` dla ról runtime. Czyszczenie wykonuje ręcznie rola
właściciela/migracyjna (owner) w oknie konserwacyjnym, po wcześniejszym
sprawdzeniu liczby rekordów:

```sql
-- Najpierw podejrzyj rekordy przeznaczone do usunięcia.
SELECT count(*)
FROM admin_audit_log
WHERE created_at < now() - interval '365 days';

-- Ręczne czyszczenie wpisów starszych niż 365 dni (owner/migration role).
DELETE FROM admin_audit_log WHERE created_at < now() - interval '365 days';
```

Nie usuwaj wierszy przez `rf_api` (brak uprawnienia) i nie zmieniaj polityki
retencji bez aktualizacji tego runbooka oraz testów uprawnień. Historia
dziennika jest objęta backupem PostGIS zgodnie z
[`restore-drill.md`](restore-drill.md).
