# Host scheduler for backups and monthly ingestion

Coolify scheduled tasks run `docker exec` inside an **already running**
container. The backup and ingestor images are one-shot jobs: their containers
exit after the work and Coolify then has nothing to exec into
(`No containers running`). After the first run the schedule silently stops.

Run the one-shot jobs from **host systemd timers** instead. Each timer starts a
fresh `docker run --rm` container, streams logs to the journal, and reports
failure through `OnFailure=`.

## Files

| File | Purpose |
| --- | --- |
| `rf-backup-postgis.service` / `.timer` | Daily PostGIS dump at 02:00 UTC. |
| `rf-backup-seaweedfs.service` / `.timer` | Daily SeaweedFS archive at 02:30 UTC. |
| `rf-ingest-monthly.service` / `.timer` | `run --all` on the first day of the month at 04:00 UTC. |
| `rf-job-failure@.service` | Template unit invoked by `OnFailure=`; posts to the operator webhook. |
| `rf-job-failure.sh` | Webhook sender installed to `/usr/local/bin`. |
| `env/*.env.example` | Environment file templates; the real files live in `/etc/rf` mode 0600. |
| `install.sh` | Installs units and validates the env files. |

All timers use explicit `UTC` calendar events, so the host timezone does not
change the schedule. `Persistent=true` runs a missed job once after downtime.
`RandomizedDelaySec` avoids two jobs starting at the same second.

## 1. Pull and tag the CI-built images

The units reference local tags because Coolify's image names are generated.
The host never builds first-party images: CI publishes immutable
`sha-<commit>` tags and the release ticket records their digests. Pull the
exact release tags from GHCR and retag them for the units:

```bash
docker login ghcr.io   # once per host; use a PAT with read:packages

docker pull ghcr.io/kubaeror/rf-platform/backup:sha-<commit>
docker pull ghcr.io/kubaeror/rf-platform/ingestor:sha-<commit>

# Compare these digests with the ones recorded in the release ticket. The
# `Digest:` line printed by docker pull is also acceptable.
docker buildx imagetools inspect ghcr.io/kubaeror/rf-platform/backup:sha-<commit>
docker buildx imagetools inspect ghcr.io/kubaeror/rf-platform/ingestor:sha-<commit>

docker tag ghcr.io/kubaeror/rf-platform/backup:sha-<commit> rf-backup
docker tag ghcr.io/kubaeror/rf-platform/ingestor:sha-<commit> rf-ingestor

# Coolify's network name: use the output in the units if it is not "coolify".
docker network ls | grep -i coolify
```

Do not run `docker build` for these images, and do not use `latest` or a moving
tag: a host build bypasses the CI scan and can differ from the bytes Coolify
runs. Pull and retag after every reviewed release on every host that runs the
timers.

If the network is not `coolify`, edit `--network coolify` in the three job
units. The containers must reach the PostGIS/SeaweedFS service names on that
network.

## 2. Create the environment files

Copy each example out of `deploy/scheduler/env/`, fill in production values, and
lock it down. Secrets stay in these files; they are never placed in a unit
`ExecStart` line or in `ps` output.

```bash
sudo install -d -m 0700 /etc/rf
for name in backup-postgis backup-seaweedfs ingest alert; do
  sudo install -m 0600 "deploy/scheduler/env/$name.env.example" "/etc/rf/$name.env"
  sudoedit "/etc/rf/$name.env"
done
```

- `/etc/rf/backup-postgis.env` — `rf_backup` URL (for `pg_dump` and the
  append-only `backup_runs` status row), off-host backup bucket and
  credentials, PostGIS healthcheck.
- `/etc/rf/backup-seaweedfs.env` — the same `rf_backup` URL
  (`BACKUP_DATABASE_URL`, for the append-only `backup_runs` status row),
  backup bucket and credentials, SeaweedFS healthcheck. Leave
  `SEAWEEDFS_DATA_DIR=/data`; the unit binds the snapshot there.

Both backup env files must define `BACKUP_DATABASE_URL` pointing at the
`rf_backup` role; the SeaweedFS job uses it only to append its status row, so
omitting it from `/etc/rf/backup-seaweedfs.env` leaves the SLO “Backup
SeaweedFS” card empty (“Brak zapisu backupu”) and the
`rf_backup_last_success_timestamp_seconds{kind="SEAWEEDFS"}` gauge at `0`.
- `/etc/rf/ingest.env` — `rf_ingestor` URL, `rf-raw` S3 credentials, ingest
  limits.
- `/etc/rf/alert.env` — operator webhook used only by the failure unit.

The backup bucket must be off the Coolify host and use credentials separate
from `rf-raw`.

## 3. Prepare the SeaweedFS snapshot

`backup-seaweedfs.sh` tars **one directory**. A tar of a live volume is not a
consistent snapshot, so the unit mounts `/srv/seaweedfs-snapshot` read-only.
Before 02:30 UTC, refresh that path from an atomic volume/filesystem snapshot
(LVM, ZFS, btrfs, or a quiesced copy), for example:

```bash
# Example only: use the snapshot mechanism this host actually provides.
sudo zfs snapshot tank/seaweedfs@backup-$(date -u +%F)
sudo mount -o ro tank/seaweedfs@backup-$(date -u +%F) /srv/seaweedfs-snapshot
```

If the volume cannot be snapshotted, stop the SeaweedFS service, copy the data
directory to `/srv/seaweedfs-snapshot`, and start it again. Do not point the
unit at the live `/data`. The archive script fails on an empty or mis-mounted
directory before uploading anything.

## 4. Install and enable

```bash
sudo ./deploy/scheduler/install.sh
sudo systemctl enable --now \
  rf-backup-postgis.timer \
  rf-backup-seaweedfs.timer \
  rf-ingest-monthly.timer
```

Verify the schedule and the next run:

```bash
systemctl list-timers 'rf-*'
systemctl status rf-backup-postgis.timer rf-backup-seaweedfs.timer rf-ingest-monthly.timer
systemd-analyze verify /etc/systemd/system/rf-*.service /etc/systemd/system/rf-*.timer
```

## 5. Logs and failure alerts

Each job writes stdout/stderr to the journal under its own identifier:

```bash
journalctl -u rf-backup-postgis.service -n 200 --no-pager
journalctl -u rf-backup-seaweedfs.service -n 200 --no-pager
journalctl -u rf-ingest-monthly.service -n 200 --no-pager
journalctl -u 'rf-job-failure@*' -n 50 --no-pager
```

- `OnFailure=rf-job-failure@%N.service` posts the failed unit name to
  `RF_ALERT_WEBHOOK_URL` from `/etc/rf/alert.env`. This is the immediate
  failure signal.
- The per-job `BACKUP_HEALTHCHECK_URL` is the **missed-run** signal. The script
  pings only after a verified upload; the external monitor (Healthchecks.io,
  Uptime Kuma, or equivalent) alerts when the ping stops. Keep the two backup
  healthchecks separate so the monitor names the failed job.
- The ingestor has no healthcheck ping; its failure signal is `OnFailure` plus
  the watchdog ingest-staleness alert and the `ingest_runs` row.

Test the failure path once during installation:

```bash
sudo systemctl start rf-job-failure@rf-backup-postgis.service
journalctl -u 'rf-job-failure@*' -n 20 --no-pager
```

## 6. Release check: prove a manual run produced data

Run each timer's service once after installing or changing the schedule. A
timer that merely shows `active` has not proved that the job writes anything.

**PostGIS.** Start the service and require a new object:

```bash
sudo systemctl start rf-backup-postgis.service
journalctl -u rf-backup-postgis.service -n 50 --no-pager

# The run must print "uploaded backup to s3://..." and this must succeed.
aws --endpoint-url "$BACKUP_S3_ENDPOINT" --region "$BACKUP_S3_REGION" \
  s3api head-object --bucket rf-backups \
  --key "postgis/rf-postgis-$(date -u +%F).dump"
```

**SeaweedFS.** Same pattern:

```bash
sudo systemctl start rf-backup-seaweedfs.service
journalctl -u rf-backup-seaweedfs.service -n 50 --no-pager

aws --endpoint-url "$BACKUP_S3_ENDPOINT" --region "$BACKUP_S3_REGION" \
  s3api head-object --bucket rf-backups \
  --key "seaweedfs/seaweedfs-$(date -u +%F).tgz"
```

Both backup runs also append terminal rows to `backup_runs`; verify the
SeaweedFS row landed when `BACKUP_DATABASE_URL` is present:

```bash
psql "$OWNER_DATABASE_URL" -c \
  "SELECT backup_kind, status, finished_at, size_bytes, error
   FROM backup_runs WHERE backup_kind = 'SEAWEEDFS'
   ORDER BY id DESC LIMIT 3;"
```

**Monthly ingestion.** Start the service and require a new `SUCCEEDED` row:

```bash
sudo systemctl start rf-ingest-monthly.service
journalctl -u rf-ingest-monthly.service -n 200 --no-pager

psql "$OWNER_DATABASE_URL" -c \
  "SELECT source_type, status, started_at, finished_at
   FROM ingest_runs
   WHERE started_at > now() - interval '6 hours'
   ORDER BY started_at DESC;"
```

The release check passes only when the `/app/uke-ingestor run --all` output
shows every source and the query shows a fresh row for each source (or an
explicit `FAILED` row that is understood and fixed before the release).

## Timezone and retention

- The units schedule in **UTC** (`OnCalendar=... UTC`). Change all three timers
  together if operations requires another window; never mix local and UTC.
- Keep 14 daily plus one monthly copy as described in
  [`deploy/coolify.md`](../../deploy/coolify.md#backups). The monthly copy and
  S3 lifecycle rules are separate from these timers.
- A timer that is disabled, a host that is down longer than the retention
  window, or a snapshot path that stops refreshing shows up as a missed
  healthcheck ping. Check `systemctl list-timers` and the monitor after every
  host maintenance.
