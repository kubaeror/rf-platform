# Step 4 API + RF Handoff — after Task 7 implementation

## Current state

- Worktree: `/home/ubuntu/.local/share/opencode/worktree/f5f2ba/step4-api-rf`
- Branch: `step4-api-rf`
- Base: `8bca7e9` (`merge: add uke ingestor step 3`)
- HEAD: `0ddf6c3` (`feat: add authenticated mvt tiles`)
- Plan: `/home/ubuntu/.opencode/plan/2026-10-27-step4-api-rf.md`
- SDD workspace: `.superpowers/sdd/2026-10-27-step4-api-rf/`
- Ledger: `.superpowers/sdd/2026-10-27-step4-api-rf/progress.md`
- Model routing: implementers `opencode-go/deepseek-v4.1-flash#high`; reviewers `opencode-go/deepseek-v4.1-flash#max`; final review `opencode-go/glm-5.3-flash#max`
- Do not merge or delete this worktree until all 12 tasks and the final review are clean.

## Progress

| Task | Scope | Commit range | State |
| --- | --- | --- | --- |
| 1 | RF engine propagation + CHIRP | `8bca7e9..a9d681a` | complete, review clean |
| 2 | API config/errors/auth primitives | `a9d681a..7180697` | complete, review clean |
| 3 | Auth/admin/seed CLI | `7180697..5c80d19` | complete after 3 Important fixes |
| 4 | State-history migration + ingestor GUC | `5c80d19..35a97d3` | complete, review clean |
| 5 | State-history backfill CLI | `35a97d3..1932c32` | complete after 2 Important fixes |
| 6 | Station list/detail/history | `1932c32..27af6e9` | complete, review clean |
| 7 | Authenticated MVT tiles | `27af6e9..0ddf6c3` | **implementation complete; review pending** |

Task 7 implementation report: `.superpowers/sdd/2026-10-27-step4-api-rf/task-7-report.md`.
Task 7 review package: `.superpowers/sdd/2026-10-27-step4-api-rf/review-27af6e9..0ddf6c3.diff`.
The Task 7 reviewer dispatch was interrupted before returning a verdict. Re-dispatch the reviewer with that package; do not mark Task 7 complete until the review is clean or findings are parked at the cap.

Remaining tasks: 7 review, 8 scanner, 9 LOS, 10 CHIRP, 11 admin ingest-runs, 12 integration/smoke/CI/docs.

## Environment

- Project PostGIS is reachable at `postgres://rf:rf_dev_password@localhost:5433/rf_platform` (`rf-postgis-test` container).
- Port 5432 on this host is an unrelated PostgreSQL listener that rejects the `rf` credentials. The code is port-agnostic; the plan/CI use 5432 when it points at the project database.
- Redis: `redis://127.0.0.1:6379`.
- DB/Redis tests are `#[ignore]`; run them explicitly.
- The worktree has no `.env`; pass `DATABASE_URL`/`REDIS_URL` directly.
- `pdftotext` is not installed on the host; not needed for Step 4 API tests.

## Next action

1. Generate/keep the Task 7 brief (`task-7-brief.md`) and dispatch the Task 7 reviewer on `opencode-go/deepseek-v4.1-flash#max` with:
   - brief: `.superpowers/sdd/2026-10-27-step4-api-rf/task-7-brief.md`
   - report: `.superpowers/sdd/2026-10-27-step4-api-rf/task-7-report.md`
   - diff: `.superpowers/sdd/2026-10-27-step4-api-rf/review-27af6e9..0ddf6c3.diff`
2. Run the fix loop if needed; mark Task 7 complete in the ledger.
3. Continue Task 8 (scanner) via `task-brief ... 8`, then Tasks 9–12.
4. Final whole-branch review on the most capable model, then `finishing-a-development-branch`.

## Useful commands

```bash
cd /home/ubuntu/.local/share/opencode/worktree/f5f2ba/step4-api-rf

# Generate the next task brief
bash /home/ubuntu/.cache/opencode/npm/git-superpowers-0958a5557860/1792951006599/node_modules/superpowers/skills/subagent-driven-development/scripts/task-brief \
  /home/ubuntu/.opencode/plan/2026-10-27-step4-api-rf.md 8

# Review package
bash /home/ubuntu/.cache/opencode/npm/git-superpowers-0958a5557860/1792951006599/node_modules/superpowers/skills/subagent-driven-development/scripts/review-package \
  /home/ubuntu/.opencode/plan/2026-10-27-step4-api-rf.md <BASE> <HEAD>

# API DB tests
DATABASE_URL=postgres://rf:rf_dev_password@localhost:5433/rf_platform \
REDIS_URL=redis://127.0.0.1:6379 \
  cargo test -p api-server -- --ignored

# Full crate checks
cargo test -p api-server
cargo fmt --all --check
cargo clippy -p api-server --all-targets -- -D warnings
```

## Rulings and notes carried forward

- `admin create` uses only `DATABASE_URL`; `serve` uses full `ApiConfig`.
- Test state reads `REDIS_URL` (fallback 6379); DB tests run against 5433 here.
- Deactivating a user deletes their sessions; reactivation does not restore old cookies.
- State-history triggers record multiple rows per snapshot; readers take newest `(snapshot_date, id)`.
- Historical station/channel state is exact from `0007` onward; network-site history is exact from `0007` onward and backfilled current-only before it.
- Historical source provenance is current-only; station/channel state is historical.
- MVT uses `ST_Transform(...,3857)` because `ST_TileEnvelope` is 3857 while the live geometry is 4326; the plan's literal SQL mixed SRIDs.
- MVT route is registered without the suffix and accepts `.mvt` on the `y` segment.
- No community, watchdogs, live feeds, DEM, reference-channel map layer, or frontend in Step 4.

## Deferred minor findings

See the ledger's per-task “minor (deferred)” lines. The final whole-branch review must triage them. Notable themes: auth timing/rate-limit hardening, config secret Debug, bbox geography index usage, duplicated SQL helpers, test-depth gaps, backfill metadata loss, MVT cache headers, and historical source provenance.

## Compact checklist

1. Read this handoff and the ledger.
2. Verify `git status` clean and HEAD `0ddf6c3`.
3. Re-dispatch the Task 7 reviewer.
4. Continue Task 8–12; do not merge/delete before the final review is clean.
