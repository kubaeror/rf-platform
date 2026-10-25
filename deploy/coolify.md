# Coolify deployment guide

Production runs on a single Coolify instance with manually triggered
deployments. This guide covers the foundation stack: PostGIS, Redis, SeaweedFS,
and the API. Frontend, workers, and the watchdog are added in later steps.

## Resources

| Resource | Coolify type | Image / source | Purpose |
| --- | --- | --- | --- |
| PostGIS | Database (PostgreSQL) | `postgis/postgis:18-3.6` | System of record for all station data. |
| Redis | Database (Redis) | `redis:8.10.2-alpine` | Cache and ephemeral coordination only. |
| SeaweedFS | One-click service | SeaweedFS | S3-compatible storage for raw snapshots. |
| API | Git application | `backend/Dockerfile` | Axum HTTP API on port 8080. |
| Frontend | Git application (later) | TBD | Map UI with attribution. |
| Workers | Git application (later) | TBD | Ingest and live workers. |
| Watchdog | Git application (later) | TBD | Health notifications. |

Create the resources in that order so the API can reach its dependencies on
first boot.

## 1. PostGIS

- **Image:** `postgis/postgis:18-3.6`
- **Environment:**
  - `POSTGRES_USER` — application role, not `postgres`.
  - `POSTGRES_PASSWORD` — generated long random value; store it in Coolify only.
  - `POSTGRES_DB` — `rf_platform`.
- **Persistent volume:** mount at `/var/lib/postgresql`. PostgreSQL 18 keeps
  its cluster under this path; using an older `/var/lib/postgresql/data`
  mount would bypass the 18 layout.
- **Public port:** do not publish 5432. The API connects over the internal
  Coolify network.
- **Healthcheck:** `pg_isready -U "$POSTGRES_USER" -d "$POSTGRES_DB"`.
- **Backups:** add a scheduled backup to S3 (see [Backups](#backups)).

After the first start, confirm PostGIS is available:

```sql
SELECT postgis_full_version();
```

The API's pre-deployment migration creates the extensions, so an empty
database is expected before the first deploy.

## 2. Redis

- **Image:** `redis:8.10.2-alpine`
- **Purpose:** cache only. No station data, sessions of record, or queues that
  must survive a restart.
- **Persistence:** no volume is required.
- **Backups:** none. Redis is disposable; if it is lost, the API and workers
  repopulate caches on demand.
- **Public port:** do not publish 6379.
- **Healthcheck:** `redis-cli ping`.

## 3. SeaweedFS

- **Type:** Coolify one-click SeaweedFS service.
- **Persistent volume:** mount the data directory (for example `/data`) so raw
  snapshots survive redeploys.
- **S3 credentials:** generate a dedicated access key and secret in the
  SeaweedFS configuration. Do not reuse the local development credentials.
- **Bucket:** create `rf-raw` after the service is running.
- **Internal endpoint:** `http://<seaweedfs-service>:8333` for the API and
  workers. Do not expose the S3 API publicly unless a specific source requires
  it.
- **Backups:** snapshot or copy the data volume (see [Backups](#backups)).

Raw files are immutable source snapshots. Losing them means re-downloading
from the original publisher, which may no longer be possible, so treat the
volume as durable data.

## 4. API

- **Type:** Git application pointing at this repository.
- **Base directory:** `backend`
- **Dockerfile:** `Dockerfile`
- **Port:** `8080`
- **Healthcheck path:** `/health`
- **Restart policy:** unless stopped.

The Dockerfile builds `api-server` in release mode, installs the pinned
`sqlx` binary, and copies migrations to `/app/migrations`. The runtime image
contains no Rust toolchain.

### Environment variables

| Key | Value |
| --- | --- |
| `DATABASE_URL` | `postgres://<user>:<password>@<postgis-service>:5432/rf_platform` |
| `REDIS_URL` | `redis://<redis-service>:6379` |
| `API_BIND` | `0.0.0.0:8080` |
| `RUST_LOG` | `info` (use `debug` only while diagnosing) |
| `S3_ENDPOINT` | `http://<seaweedfs-service>:8333` |
| `S3_REGION` | `us-east-1` |
| `S3_ACCESS_KEY` | SeaweedFS access key generated for production |
| `S3_SECRET_KEY` | SeaweedFS secret generated for production |
| `S3_BUCKET` | `rf-raw` |
| `SESSION_SECRET` | Long random value generated for production |
| `MAP_STYLE_URL` | `https://tiles.openfreemap.org/styles/dark` |
| `APRS_ENABLED` | `false` until live workers are deployed |

Set every secret in Coolify's environment UI. Never commit production values,
and never reuse the throwaway credentials from `.env.example`.

### Pre-deployment command

Set the pre-deployment command to:

```bash
sqlx migrate run --source /app/migrations
```

This runs inside the built image, where `/app/migrations` contains migrations
`0001`–`0006`. It must succeed before the new container starts; if a migration
fails, Coolify aborts the deployment and the previous container keeps serving.

### Deployment settings

In **Advanced > Deployment > Auto deploy**, select **Manual deployments only**.
This is required:

- No auto-deploy on push.
- No Git webhooks.
- No preview deployments (leave Preview Deployments disabled).
- Deploy only by pressing **Deploy** in Coolify after reviewing the commit.

Coolify may still show a webhook URL; leave it unconfigured in the Git
provider.

### Domains

Until a real domain is supplied, use the temporary domain Coolify generates or
an `sslip.io` hostname pointing at the server IP, for example
`https://rf-api.203-0-113-10.sslip.io` (replace the dashed IP with the actual
server address). Point the API resource at port `8080` and enable HTTPS.
Replace the temporary hostname with the real domain when it is available; no
code changes are needed.

## Backups

Three different durability rules apply:

- **PostGIS — back up.** Schedule a daily `pg_dump` (custom format) to the
  S3-compatible bucket. Run it from a small backup job image that contains
  `postgresql-client` and `aws-cli` (the PostGIS image contains neither),
  pointing at the PostGIS service over the internal network:

  ```bash
  pg_dump --format=custom --no-owner --file=/tmp/rf.dump "$DATABASE_URL"
  aws --endpoint-url "$S3_ENDPOINT" s3 cp /tmp/rf.dump "s3://rf-backups/postgis/$(date +%F).dump"
  ```

  Keep at least 14 daily copies plus one monthly copy, and test a restore into
  a scratch database before relying on it:

  ```bash
  pg_restore --clean --if-exists --no-owner --dbname "$SCRATCH_DATABASE_URL" /tmp/rf.dump
  ```

  Use a separate bucket or prefix from `rf-raw` so raw snapshots and database
  dumps have independent retention.

- **SeaweedFS — back up.** Snapshot or copy the data volume on the same
  schedule as PostGIS. Raw snapshots cannot always be re-downloaded from the
  publisher, so keep them for as long as the derived data is retained.

- **Redis — do not back up.** It is cache only; a restart is a cold cache, not
  data loss.

Store backup credentials in Coolify, not in the repository, and verify that
scheduled backups actually run by checking object timestamps.

## Upgrades and rollback

1. Review the commit and any new migration locally.
2. Press **Deploy** in Coolify (manual only).
3. Watch the pre-deployment `sqlx migrate run` step and the `/health`
   healthcheck.
4. If the API fails readiness, roll back to the previous image in Coolify.

Migrations are forward-only. Take a PostGIS backup before deploying a commit
that adds a migration, because rollback restores code, not schema.

## Post-deploy checks

```bash
curl -fsS https://<api-host>/health
curl -fsS https://<api-host>/ready
```

`/health` returning `{"status":"ok"}` proves the process is up. `/ready`
returning `{"status":"ready","db":"ok","redis":"ok"}` proves PostGIS and Redis
are reachable from the container. A `503` means a dependency or its credentials
are wrong; check the API logs in Coolify first, then the PostGIS and Redis
resources.
