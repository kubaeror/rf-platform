# UKE Ingestor Handoff — after Task 8

## Current state

- Repo worktree: `/home/ubuntu/.local/share/opencode/worktree/f5f2ba/uke-ingestor`
- Branch: `uke-ingestor`
- HEAD before this handoff: `6673940` (`fix: use canonical radiolink values and select workbook`)
- Base (Master): `6919dc7` (`docs: add uke ingestor implementation plan`)
- Plan: `docs/superpowers/plans/2026-10-26-uke-ingestor.md`
- SDD ledger: `.superpowers/sdd/2026-10-26-uke-ingestor/progress.md` (git-ignored, persists in this worktree)
- Task briefs/reports: `.superpowers/sdd/2026-10-26-uke-ingestor/`
- Model routing: implementers `opencode-go/deepseek-v4.1-flash#high`; reviewers `opencode-go/deepseek-v4.1-flash#max`
- Do **not** delete this worktree until the branch is merged; the ledger and reports are not in git.

## Progress

Tasks 1–8 are complete and reviewed:

| Task | Scope | Commit range |
| --- | --- | --- |
| 1 | core-models Step 3 support types | `6919dc7..228262c` |
| 2 | ingestor crate foundation | `228262c..28d893a` |
| 3 | HTTP, dane.gov.pl discovery, S3 archive | `28d893a..5861a86` (fix `896b460..5861a86`) |
| 4 | UKE BIP and PLK discovery | `5861a86..ababf05` |
| 5 | DB writer, history, expiration | `ababf05..9778187` (fix `1bc89a6..9778187`) |
| 6 | source helpers, accumulator, pipeline | `db358d5..3870896` (fix `7fd1b39..3870896`) |
| 7 | RRL parser | `3870896..e42e2db` (fix `d80c497..e42e2db`) |
| 8 | radiolink parser | `e42e2db..6673940` (fix `dc0765b..6673940`) |

Verification at `6673940`: `cargo test --workspace` → **204 passed, 17 ignored** (2 API + 102 core-models + 100 uke-ingestor). The ignored tests are 14 DB tests, 2 pipeline DB tests, and 1 `pdftotext` integration test. `cargo fmt --all --check` and clippy are clean on the task trees.

## Next task

**Task 9: PWP parser** — not started.

- Brief: generate with the SDD `task-brief` script for task 9.
- Files: `backend/crates/uke-ingestor/src/sources/pwp.rs`, `tests/pwp.rs`; add `pub mod pwp;` in `sources/mod.rs`.
- Do not wire `Source::parse`; Task 17 owns that.
- The plan's Task 9 has the exact headers, test rows, grouping, packed DMS, GHz/dBm, TERYT, and date normalization (`DD-MM-YYYY` → `DD.MM.YYYY`).
- The next implementer dispatch should use the same report path pattern: `.superpowers/sdd/2026-10-26-uke-ingestor/task-9-report.md`.

Remaining tasks: 9 PWP, 10 broadcast radio, 11 TV, 12 amateur, 13 GSM, 14 airport PDF, 15 registry PDFs, 16 PKP + reference, 17 orchestration/deploy/CI/docs, 18 acceptance.

## Environment

- Local compose stack is running at `127.0.0.1:5432` (PostGIS 18/3.6), `127.0.0.1:6379` (Redis), `127.0.0.1:8333` (SeaweedFS).
- DB URL for tests: `postgres://rf:rf_dev_password@localhost:5432/rf_platform`.
- `.env` is absent in this worktree; use `DATABASE_URL=...` directly. Do not commit `.env`.
- `pdftotext` is not installed on the host; airport/registry parser tests use text fixtures. The Task 17 Dockerfile installs `poppler-utils`.
- Do not start a second compose project; the foundation stack is already running.

## SDD resume commands

```bash
cd /home/ubuntu/.local/share/opencode/worktree/f5f2ba/uke-ingestor

# Generate the next task brief
bash /home/ubuntu/.cache/opencode/npm/git-superpowers-0958a5557860/1792951006599/node_modules/superpowers/skills/subagent-driven-development/scripts/task-brief \
  docs/superpowers/plans/2026-10-26-uke-ingestor.md 9

# After implementation, package the diff for review
bash /home/ubuntu/.cache/opencode/npm/git-superpowers-0958a5557860/1792951006599/node_modules/superpowers/skills/subagent-driven-development/scripts/review-package \
  docs/superpowers/plans/2026-10-26-uke-ingestor.md <BASE> <HEAD>
```

Record `BASE=$(git rev-parse HEAD)` before each implementer dispatch. Reviewers get the brief, report, diff file, and global constraints.

## Rulings made so far

- One big plan for all Step 3 sources; 18 tasks.
- Raw archive before DB; S3 failure prevents DB writes.
- Amateur city-only records use `location NULL` + `UNKNOWN`; geocoding is deferred.
- RODO: never persist amateur applicant/enduser names, streets, house numbers; only callsign/city/lat/lng/technical data.
- Radiolink: one station per link group; canonical lower-first endpoints; canonical EIRP/height/polarization/bearing; AB/BA collapse.
- `CONFIRMED_DEAD` is a terminal human-confirmed state and is not downgraded by source absence.
- Expiration only on a complete, non-empty parse with zero skipped issues and only when the selected snapshot is the true latest for its dataset.
- `--fixture-dir` uses a local `manifest.json` and never calls discovery.
- `occurrence_count` is the exact-duplicate count of the selected station variant, not a sum/max across variants.
- Network-site expiration by `source_type='GSM'` covers both GSM and GSM-R (the GSM snapshot includes GSM-R).
- History JSON includes every persisted row-hash field, beyond the brief's original list.
- Separate ingestor image `backend/Dockerfile.ingestor` with `poppler-utils`, non-root, no public port.
- One-shot CLI; scheduling is external (Coolify scheduled task).

## Deferred minor findings

See the ledger's “Deferred minor findings” section for the full list. The main recurring themes:

- parser edge-case/test gaps (blank fields, invalid values, real 28-column fixtures, limit=0);
- raw JSON normalization/typed-cell fidelity;
- row numbers are data-relative;
- `pdftotext` integration test not run on host (documented in README; deferred-remediation Task 4.7);
- RRL typed-cell change will re-insert affected RRL `station_sources` rows once on the first post-fix re-ingest because `source_row_hash` changes (documented in README; deferred-remediation Task 4.7);
- `Config` secrets in `Debug`, invalid `RUST_LOG` fallback, non-Unicode env handling;
- S3 filename sanitization/empty env/URL resolver edge cases;
- network-site provenance refresh/counts, `ReferenceChannelRow.geometry`;
- `run_snapshots` ignores snapshot/cutoff, partial counts on error, `rows_read` max.

The final whole-branch review must triage these before merge.

## Compact checklist

1. Read this handoff.
2. Read the plan and ledger.
3. Verify `git status` is clean and HEAD is the handoff commit.
4. Continue with Task 9 via SDD; do not skip the task review.
5. Do not merge or delete the worktree until Task 18 and the final review are clean.
