# Post-launch backlog

This is the tracked list of production hardening that is **still deliberately
deferred** after the launch baseline (schema 62; last refreshed 2026-12-19).
Work that shipped after the original launch-readiness review is recorded under
[Shipped since the launch baseline](#shipped-since-the-launch-baseline) so the
reasons and evidence stay discoverable; it is no longer tracked as outstanding
backlog. The goal is to keep each remaining deferral explicit, give it a rough
priority, and state an exit condition so it can be promoted into a planned
change with its own review and tests.

The launch baseline is documented in [`README.md`](../../README.md),
[`deploy/coolify.md`](../../deploy/coolify.md), and the
[restore drill runbook](restore-drill.md). This backlog does not weaken those
rules; until an item below is implemented, the baseline behavior applies.

## How to use this list

- **P1** — schedule in the first post-launch quarter; revisit before exposing
  the platform to more users or data.
- **P2** — next planned hardening cycle; important but not a launch blocker.
- **P3** — opportunistic or tooling-only; do it with a related dependency
  refresh, not as an urgent change.

Each item states the current behavior, why it is post-launch, and what
"done" means. Priorities are about risk and effort, not a promise of dates.
Re-check this list after an incident, a dependency refresh, a hosting change,
or a PostgreSQL major upgrade.

| Item | Priority | Why it is not a launch blocker |
| --- | --- | --- |
| [PostgreSQL PITR and HA](#postgresql-pitr-and-ha) | P1 | Daily verified dumps already meet the 24 h RPO target; PITR/HA is a larger platform change. |
| [Login CSRF and Origin check](#login-csrf-and-origin-check) | P1 | The existing double-submit CSRF protects authenticated writes; login CSRF needs a separate pre-auth design. |
| [MFA, SSO, and OIDC](#mfa-sso-and-oidc) | P2 | Local Argon2 passwords and a private user base are acceptable for launch. |
| [Structured logs, metrics, and OpenTelemetry](#structured-logs-metrics-and-opentelemetry) | P2 | Metrics and alerts now ship; JSON logs/OTel tracing need a target backend and owner. |
| [Shorter idle sessions and breached-password checks](#shorter-idle-sessions-and-breached-password-checks) | P2 | A 30-day session TTL is acceptable for a private platform; breach checks need an egress/privacy decision. |
| [Self-hosted map tiles and OpenFreeMap risk](#self-hosted-map-tiles-and-openfreemap-risk) | P2 | The external style works at launch; losing it breaks the map, not the API or data. |
| [Per-user limits for `/scan` and MVT](#per-user-limits-for-scan-and-mvt) | P2 | Authenticated, small user base and bounded query sizes; a hostile authenticated user can still cost database time. |
| [SBOM, image scanning, and signing](#sbom-image-scanning-and-signing) | P2 | SBOM/provenance and Trivy scans ship in CI; image signing and deploy-time verification are the remaining supply-chain step. |
| [Staging auto-deploy](#staging-auto-deploy) | P3 | CI already deploys a green `Master` to staging; only credential and rollback hardening remains. |
| [Remaining dev-only npm audit findings](#remaining-dev-only-npm-audit-findings) | P3 | Production dependencies report zero vulnerabilities; findings are in dev/build tooling. |

## Shipped since the launch baseline

### Admin audit log

Shipped in Wave 4 (migration `0052_admin_audit_log.sql`). State-changing admin
API requests append actor, normalized action/target, outcome, method/path-only
detail, source IP, and timestamp to `admin_audit_log`; `rf_api` has
`SELECT`/`INSERT` only, `rf_backup` has `SELECT`, and every other service role
and `PUBLIC` are denied. The API exposes the read-only
`GET /api/v1/admin/audit` endpoint and `/admin/audit` page; retention is a
365-day owner-only manual cleanup documented in the
[admin audit runbook](admin-audit.md). The old P1 backlog item is closed.

### Frontend error boundary

Shipped in the frontend hardening pass. `RootErrorBoundary` wraps the app in
`frontend/src/main.tsx`, and the router has route-level error pages for lazy
load/render failures. The fallback shows a Polish message, **Spróbuj ponownie**,
and **Wróć do mapy** without exposing the underlying exception; tests cover
provider/render throws, reset, and route-error hierarchy. No error payload is
sent off-host; any future reporter must be redacted and reviewed before adding
egress.

### Prometheus metrics and alerts

Shipped in Wave 5 Task 8. `GET /metrics` is mounted outside auth/CSRF but is
fail-closed behind `METRICS_ENABLED` and a non-empty bearer
`METRICS_BEARER_TOKEN` (`404` when disabled/unconfigured, `401` on a bad
header/token), exposes low-cardinality HTTP, gauge, request-log-drop, worker,
source-freshness, ingest, alert, and backup-age metrics, and is documented with
scrape configuration and alert rules in the [metrics runbook](metrics.md) and
[`deploy/prometheus/alerts.yml`](../../deploy/prometheus/alerts.yml). JSON log
output and OpenTelemetry tracing remain deferred under
[Structured logs, metrics, and OpenTelemetry](#structured-logs-metrics-and-opentelemetry).

### SBOM, provenance, and image scanning

Shipped in CI. Every published image and the migration image are built for
`linux/amd64` with BuildKit `sbom: true` and `provenance: true`, scanned with
Trivy (`CRITICAL,HIGH`, `ignore-unfixed`) in both the `images` job and the
`promote` tag rescan, and recorded by immutable digest artifact. Digest
verification in `scripts/coolify-deploy.sh` proves the deployed bytes match the
successful `Master` artifact. Image signing and deploy-time signature
verification remain deferred under
[SBOM, image scanning, and signing](#sbom-image-scanning-and-signing).

### CI-driven staging deployment

Shipped in CI. On a green `Master` push, the `deploy-staging` job runs after
`images` when `vars.COOLIFY_BASE_URL` is configured; production runs only for
`v*` tags after `promote` and the `production` GitHub Environment approval when
`vars.COOLIFY_PROD_BASE_URL` is configured. Coolify's own Git auto-deploy,
webhooks, and preview deployments stay disabled, so the CI-driven path remains
the only deployment trigger. Residual credential and rollback hardening is
tracked under [Staging auto-deploy](#staging-auto-deploy).

## PostgreSQL PITR and HA

- **Current behavior:** one PostgreSQL 18 + PostGIS instance. Backups are daily
  custom-format dumps to an off-host bucket, retained 14 daily plus one
  monthly, with a 24 h RPO and a sub-4 h RTO target proven by the quarterly
  restore drill. There is no WAL archiving, point-in-time recovery, streaming
  replica, or automatic failover.
- **Why post-launch:** the verified daily dump already provides a recoverable
  copy and the drill proves it. PITR and HA change the database topology,
  backup scripts, monitoring, and restore runbook; that is a planned project,
  not a release fix. The current runbook explicitly lists PITR and replicas as
  out of scope.
- **Priority:** P1.
- **Done when:** WAL archiving or a managed PITR capability is enabled and
  tested; a replica/failover path exists or a documented decision accepts a
  single-node RTO; the restore drill includes a PITR restore and a failover
  exercise; alerts cover archive lag and replication lag; the RPO/RTO table in
  [`restore-drill.md`](restore-drill.md) is updated with measured values.

## Login CSRF and Origin check

- **Current behavior:** state-changing authenticated routes use the
  double-submit `rf_csrf` cookie/header check, and the session cookie is
  `SameSite=Lax`. The public `POST /api/v1/auth/login` route has no CSRF token
  and no `Origin`/`Referer` validation, so a cross-site form could log a victim
  into an attacker-controlled account (login CSRF) and make later actions land
  in the wrong account.
- **Why post-launch:** it does not expose existing data or bypass authentication,
  and the double-submit check already protects authenticated writes. A correct
  fix needs a pre-auth CSRF flow (or a strict Origin allowlist) that works with
  the one-origin frontend and does not break non-browser clients; that deserves
  its own tests and a staging rollout.
- **Priority:** P1.
- **Done when:** login rejects a missing/mismatched `Origin` (or validates a
  pre-auth CSRF token) while allowing the documented `PUBLIC_BASE_URL` origin;
  the rule is covered by request-level tests; the frontend and watchdog/smoke
  callers are updated; the behavior is documented in the Coolify proxy section.

## MFA, SSO, and OIDC

- **Current behavior:** local username/password accounts with Argon2 hashes,
  a 12–128 character policy, an admin/user role split, and a per-IP/username
  login limiter. There is no TOTP/WebAuthn second factor, no SSO, and no OIDC
  identity provider.
- **Why post-launch:** the platform is private, has no public signup, and the
  current password controls are adequate for the initial trusted user set.
  MFA/SSO adds enrollment/recovery flows, provider secrets, redirect handling,
  and account-linking rules; it is a feature-sized change, not a docs fix.
- **Priority:** P2.
- **Done when:** at least one second factor can be enrolled and recovered for
  admin accounts; OIDC/SSO is available for operators if chosen; break-glass
  local admin access is documented; sessions and audit events record the
  authentication method; tests cover replay, downgrade, and recovery paths.

## Structured logs, metrics, and OpenTelemetry

- **Shipped:** Prometheus `GET /metrics`, low-cardinality HTTP/gauge metrics,
  the bearer-token fail-closed endpoint, and `deploy/prometheus/alerts.yml`
  shipped in Wave 5 Task 8; see [metrics.md](metrics.md). These are no longer
  deferred.
- **Current behavior (remaining gap):** all services still use
  `tracing_subscriber::fmt()` text logs to stdout, collected by Docker's
  `json-file` driver with local rotation. There is no JSON log mode, trace
  exporter, collector topology, or dashboard; `/health`, `/ready`, `/metrics`,
  the watchdog dead-man switch, and ingest/worker staleness alerts are the
  machine-readable operational signals.
- **Why post-launch:** one host and a small number of services are operable
  with healthchecks, logs, metrics, and the watchdog. Adding JSON logs and OTel
  tracing changes log parsing, storage, cardinality, and the alerting stack;
  doing it without a target backend would add cost with no owner.
- **Priority:** P2.
- **Done when:** services can emit structured JSON logs with request/job IDs
  and without secrets; an OTLP trace exporter and collector topology exist and
  are documented; dashboards cover the SLOs already expressed by the Prometheus
  rules; retention matches the incident-response window.

## Shorter idle sessions and breached-password checks

- **Current behavior:** sessions use a configurable absolute lifetime,
  `SESSION_TTL_DAYS`, default 30 days, with no separate idle timeout or
  re-authentication for sensitive actions. Passwords are checked for length,
  blank input, and equality with the username, but not against known-breached
  password lists.
- **Why post-launch:** a private platform with a small user base can accept the
  current absolute TTL for launch. An idle timeout changes UX and requires a
  sliding-expiry design; breached-password checks require an external
  k-anonymity/API dependency or a bundled list, plus a decision about sending
  password prefixes off-host. Both need product and privacy review.
- **Priority:** P2.
- **Done when:** an idle timeout and optional "remember me" policy are defined
  and enforced server-side; sensitive admin actions can require recent
  authentication; breached-password checks use a documented k-anonymity
  service or local corpus with no full password egress; tests cover expiry,
  clock skew, and the offline/failure path.

## Self-hosted map tiles and OpenFreeMap risk

- **Current behavior:** the frontend build defaults
  `VITE_MAP_STYLE_LIGHT_URL` to `https://tiles.openfreemap.org/styles/positron`
  and `VITE_MAP_STYLE_DARK_URL` to
  `https://tiles.openfreemap.org/styles/dark`.
  OpenFreeMap supplies the style, glyphs, sprites, and vector tiles at runtime;
  the production host therefore depends on a third-party service that the
  project does not control. If it changes terms, rate-limits, or disappears,
  the map degrades or fails while the API and database remain healthy.
- **Why post-launch:** the external style works today and the map is a read
  surface, not the system of record. Self-hosting tiles requires a tile
  pipeline, storage/CDN capacity, attribution/licence review, and a style
  migration; that is infrastructure work with ongoing cost, not a release fix.
- **Priority:** P2.
- **Done when:** a self-hosted (or contractually durable) style/tile source is
  selected and budgeted; the style, glyphs, sprites, and attribution are served
  from infrastructure the project controls or has an SLA for; the frontend can
  switch by changing `VITE_MAP_STYLE_LIGHT_URL` / `VITE_MAP_STYLE_DARK_URL`
  without a code change; a documented
  fallback style exists for provider outages; licence/attribution obligations
  are recorded.

## Per-user limits for `/scan` and MVT

- **Current behavior:** `/scan` requires authentication and clamps `limit` to
  1–1000 rows; MVT endpoints require authentication and reject `z > 22` and
  out-of-range `x`/`y`. A login limiter protects `POST /auth/login`, but there
  is no per-user request rate, concurrency quota, or cost budget for scan and
  tile traffic. A single authenticated client can issue many expensive queries.
- **Why post-launch:** the initial user set is trusted and small, and the
  existing row/zoom clamps bound each individual query. A quota system needs a
  keying decision (user vs session vs IP), shared state (Redis), `429`/headers
  semantics, and load evidence to set limits without harming normal map use.
- **Priority:** P2.
- **Done when:** per-user (and optionally per-IP) token-bucket limits cover
  `/scan`, MVT, and other expensive read paths; limits are configurable and
  documented; `429` responses include `Retry-After`; Redis failure has a
  defined fail-open/fail-closed policy; dashboards show throttled requests and
  a load test proves the limits protect PostgreSQL.

## SBOM, image scanning, and signing

- **Shipped (checked 2026-12-19):** CI builds images with BuildKit
  `sbom: true` and `provenance: true`, scans each published image and the
  migration image with Trivy (`CRITICAL,HIGH`, `ignore-unfixed`) in both the
  `images` job and the `promote` tag rescan, and records verified SHA-256
  digests in artifacts; production bases remain digest-pinned. SBOM, image
  scanning, and provenance are therefore no longer deferred.
- **Current behavior (remaining gap):** there is no cosign/sigstore image
  signature and no deploy-time signature or attestation verification. The
  deploy script checks that the registry digest matches the recorded digest
  artifact, which proves immutability but not who built or signed the image.
  SBOM/provenance attestations are attached to the images by Buildx but are
  not collected into release-ticket links or independently verified.
- **Why post-launch:** digest pinning, Trivy scanning, BuildKit provenance/SBOM
  attestations, `(cd backend && cargo audit)`, and `npm audit --omit=dev` cover the actionable
  dependency and image risks today. Signing needs a registry/identity/key
  management and verification policy, and a triage owner for scan findings.
- **Priority:** P2.
- **Done when:** CI signs every released image (for example keyless cosign or
  a managed key backed by an auditable identity); the deploy/pre-promote path
  verifies signatures and provenance before deploying a tag; the policy for
  critical/high scan findings and a remediation SLA have an owner; the release
  ticket links the SBOM/attestation, scan result, digest, and signature.

## Staging auto-deploy

- **Current behavior (2026-12-19):** the CI-driven path is implemented, but
  Coolify's own Git auto-deploy remains **Manual deployments only**. On a green
  `Master` push, `.github/workflows/ci.yml` runs `deploy-staging` after
  `images` when `vars.COOLIFY_BASE_URL` is configured; a `v*` tag runs
  `promote` and then `deploy-production` after the `production` GitHub
  Environment approval when `vars.COOLIFY_PROD_BASE_URL` is configured. Both
  verify the recorded image digests and deploy the same `sha-<commit>` images.
- **Remaining gaps:** the GitHub secrets hold long-lived Coolify API tokens
  rather than short-lived scoped deployment credentials; staging health checks
  require runner-reachable `API_PUBLIC_URL`/`FRONTEND_PUBLIC_URL` (a VPN-only
  staging host needs an unauthenticated health route or an in-network runner);
  a failed deploy stops at the first app, earlier apps keep the new image, and
  only the API has best-effort automatic rollback; recording digests in the
  release ticket and the post-deploy checklist remain manual.
- **Why post-launch:** the remaining work is credential lifetime and per-app
  rollback hardening, not a launch blocker; the current path still requires
  every release gate, digest verification, and production environment
  approval. Auto-deploy can be disabled by clearing the relevant Coolify
  repository variable.
- **Priority:** P3.
- **Done when:** staging/production deploy jobs authenticate with short-lived,
  least-privilege credentials; a failed deploy leaves the previous version
  serving for every app or rolls back automatically; health checks work
  without exposing staging publicly; and the release ticket records the SHA,
  digests, and verification results automatically.

## Remaining dev-only npm audit findings

- **Current behavior (checked 2026-12-19):** `npm audit --omit=dev` reports
  **0** vulnerabilities in production dependencies. The full `npm audit`
  reports **4 moderate** dev-only findings (0 high, 0 critical, 0 low) in the
  lockfile, all through `@lhci/cli` `0.16.1`: the direct package and its
  transitive `chrome-launcher`/`glob`/`rimraf` chain. The offered fix is the
  semver-major bump to `@lhci/cli` `0.18.0`; `eslint`, `shadcn`, and
  `typescript-eslint` findings from the original review are no longer
  reported.
- **Why post-launch:** none of these packages ships in the production bundle
  or runs in the API/workers; the CI `audit` job intentionally gates
  production dependencies only (`npm audit --omit=dev`). Forcing a semver-major
  dev-tool change for launch would risk lint, test, build, size, and
  Lighthouse regressions for no production-runtime benefit.
- **Priority:** P3.
- **Done when:** a planned dev-tool refresh upgrades `@lhci/cli`/Lighthouse to
  a version that clears the findings; the full frontend gate (lint, typecheck,
  unit tests, build, size, Lighthouse 3-run median) passes; the lockfile is
  reviewed for unrelated churn; the audit summary is updated here and in the CI
  comments.

## Review trigger

Review this backlog at least once per quarter, together with the
[restore drill](restore-drill.md), and after any of:

- a production incident or near miss involving availability, data loss, or
  account takeover;
- a major PostgreSQL, Rust, Node, or infrastructure upgrade;
- a new class of user or a public-facing exposure change;
- a change to the map provider, hosting provider, or deployment pipeline.

Move an item out of this list only when its "done when" condition is met and
the change has its own review, tests, and deployment record.
