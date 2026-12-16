# Post-launch backlog

This is the tracked list of production hardening that is **deliberately not
part of the launch release**. None of it is implemented on the
`fix/prod-readiness-followups` branch. The goal is to make the deferral
explicit, keep a rough priority, and give each item an exit condition so it can
be promoted into a planned change with its own review and tests.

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
| [Admin audit log](#admin-audit-log) | P1 | The platform starts with a small trusted admin group and no self-service admin signup. |
| [Login CSRF and Origin check](#login-csrf-and-origin-check) | P1 | The existing double-submit CSRF protects authenticated writes; login CSRF needs a separate pre-auth design. |
| [MFA, SSO, and OIDC](#mfa-sso-and-oidc) | P2 | Local Argon2 passwords and a private user base are acceptable for launch. |
| [Structured logs, metrics, and OpenTelemetry](#structured-logs-metrics-and-opentelemetry) | P2 | Healthchecks, Docker logs, and the watchdog cover launch operations on one host. |
| [Frontend error boundary](#frontend-error-boundary) | P2 | A render failure degrades the UI but does not corrupt data or expose data. |
| [Shorter idle sessions and breached-password checks](#shorter-idle-sessions-and-breached-password-checks) | P2 | A 30-day session TTL is acceptable for a private platform; breach checks need an egress/privacy decision. |
| [Self-hosted map tiles and OpenFreeMap risk](#self-hosted-map-tiles-and-openfreemap-risk) | P2 | The external style works at launch; losing it breaks the map, not the API or data. |
| [Per-user limits for `/scan` and MVT](#per-user-limits-for-scan-and-mvt) | P2 | Authenticated, small user base and bounded query sizes; a hostile authenticated user can still cost database time. |
| [SBOM, image scanning, and signing](#sbom-image-scanning-and-signing) | P2 | Digests are pinned and audit runs in CI; provenance is a supply-chain improvement. |
| [Staging auto-deploy](#staging-auto-deploy) | P3 | Manual deploys are a deliberate safety property; staging automation saves toil only. |
| [Remaining dev-only npm audit findings](#remaining-dev-only-npm-audit-findings) | P3 | Production dependencies report zero vulnerabilities; findings are in dev/build tooling. |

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

## Admin audit log

- **Current behavior:** admin actions (user create/update, alert and worker
  views, city-centroid and state-history backfills) change data or reveal
  operational state, but there is no dedicated append-only audit table.
  Application logs are text and rotate with the container.
- **Why post-launch:** the platform starts with a small trusted admin group and
  no self-service admin signup. An audit log needs a schema migration, a
  retention policy, redaction rules, and an admin read path; shipping it as a
  release fix would add a new data-retention surface without review.
- **Priority:** P1.
- **Done when:** security-relevant admin actions record actor, action, target,
  timestamp, source IP, and outcome in an append-only store; secrets and
  personal data are excluded; retention and access are documented; a read-only
  admin view exists; tests cover success and denied paths.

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

- **Current behavior:** all services use `tracing_subscriber::fmt()` text logs
  to stdout, collected by Docker's `json-file` driver with local rotation.
  `/health` and `/ready` are the only machine-readable operational signals;
  the watchdog provides a dead-man switch and ingest/worker staleness alerts.
  There is no JSON log mode, metrics endpoint, tracing exporter, or dashboard.
- **Why post-launch:** one host and a small number of services are operable
  with healthchecks, logs, and the watchdog. Adding JSON logs, metrics, and
  OTel collectors changes log parsing, storage, cardinality, and the alerting
  stack; doing it without a target backend would add cost with no owner.
- **Priority:** P2.
- **Done when:** services can emit structured JSON logs with request/job IDs
  and without secrets; a `/metrics` (or OTLP) path exposes request latency,
  error rate, pool saturation, ingest duration, worker staleness, and backup
  age; dashboards and alerts exist for the SLOs; retention matches the
  incident-response window; the deploy guide documents the collector topology.

## Frontend error boundary

- **Current behavior:** the React SPA has no top-level error boundary. An
  unexpected render error can unmount the route tree and leave a blank page;
  users must reload manually. API errors are handled by query/mutation states,
  but a component exception is not contained.
- **Why post-launch:** a render bug affects one browser session and does not
  corrupt the database or expose another user's data. A useful boundary needs
  a recovery UI, error reporting/redaction policy, and tests; that is a
  frontend feature rather than a launch-blocking correctness fix.
- **Priority:** P2.
- **Done when:** a top-level boundary (and route-level boundaries where useful)
  catches render errors, shows a retry/reload action, preserves navigation, and
  reports a redacted error ID; tests cover a throwing child, retry, and the
  no-reporting path; no tokens or personal data are sent to the reporter.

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

- **Current behavior:** CI runs `cargo audit` and `npm audit --omit=dev`, and
  production images are built from digest-pinned bases. There is no generated
  SBOM, no container image vulnerability scan, no image signature, and no
  provenance/attestation. Digests prove immutability, not who built the image.
- **Why post-launch:** the audit job and digest pins cover the most likely
  dependency risks at launch, and image scanning/signing needs a registry,
  identity, key-management, and CI-policy decision. Adding a scanner without a
  triage owner would produce alerts nobody acts on.
- **Priority:** P2.
- **Done when:** CI publishes an SBOM per image and records it with the
  release; images are scanned and the policy for critical/high findings is
  documented; images are signed and the deploy step verifies the signature;
  provenance is retained; the release ticket links the SBOM, scan result, and
  signature; an owner and remediation SLA exist.

## Staging auto-deploy

- **Current behavior:** production and staging are both **manual deployments
  only**, with no auto-deploy, Git webhooks, or preview deployments. This is a
  deliberate safety property enforced by the Coolify guide and release gates.
- **Why post-launch:** manual staging deploys cost operator time but are safe
  and already rehearsed. Auto-deploying staging would require a trusted CI
  identity, a scoped deploy token, branch/SHA provenance, and a guarantee that
  staging secrets and data never reach production; the current one-origin,
  private setup has no such pipeline yet.
- **Priority:** P3.
- **Done when:** a CI job can deploy only an already-green commit to the
  separate staging project, with a short-lived scoped credential and an
  environment approval; the deployed SHA/digest is recorded; production remains
  manual-only; staging credentials stay isolated; a failed deploy leaves the
  previous staging version running; the guide documents how to disable
  auto-deploy quickly.

## Remaining dev-only npm audit findings

- **Current behavior (checked 2026-11-08):** `npm audit --omit=dev` reports
  **0** vulnerabilities in production dependencies. The full `npm audit`
  reports **24** dev-only findings: 9 high, 13 moderate, and 2 low, across 882
  locked dependencies. npm reports 123 production and 760 dev; the production
  count includes the root project itself, so the two subtotals add to 883 while
  the deduplicated total is 882. The direct offenders are
  `@lhci/cli` (high, via Lighthouse/Puppeteer/proxy-agent), `eslint` and
  `@eslint/js` (moderate, via `minimatch`), `shadcn` (moderate, via
  `deepmerge`/`ts-morph`), and `typescript-eslint` (moderate, via
  `@typescript-eslint/*`). The offered fixes are semver-major changes or
  downgrades (for example `eslint` 9.x, `@lhci/cli` 0.13.0, `shadcn` 1.0.0).
- **Why post-launch:** none of these packages ships in the production bundle
  or runs in the API/workers; the CI `audit` job intentionally gates
  production dependencies only (`npm audit --omit=dev`). Forcing semver-major
  dev-tool changes for launch would risk lint, test, build, size, and
  Lighthouse regressions for no production-runtime benefit.
- **Priority:** P3.
- **Done when:** a planned dev-tool refresh moves `eslint`/`@eslint/js`,
  `typescript-eslint`, `shadcn`, and `@lhci/cli`/Lighthouse to versions that
  clear the findings; the full frontend gate (lint, typecheck, 328+ tests,
  build, size, Lighthouse 3-run median) passes; the lockfile is reviewed for
  unrelated churn; the audit summary is updated here and in the CI comments.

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
