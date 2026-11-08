#!/usr/bin/env bash
set -euo pipefail

# Configure GitHub branch protection for the release branch. The required
# checks match the gate jobs in .github/workflows/ci.yml. Applying protection
# is a repository-wide side effect, so the script only previews by default;
# pass --apply explicitly after reviewing the JSON.
#
# Requires an authenticated `gh` with admin rights on the repository. The
# branch defaults to Master and can be overridden with BRANCH, for example
#   BRANCH=main ./scripts/setup-branch-protection.sh --apply

branch="${BRANCH:-Master}"
mode=""

usage() {
  cat <<'USAGE'
Usage: scripts/setup-branch-protection.sh (--dry-run | --apply)

  --dry-run   Print the branch-protection JSON that would be sent; no API call.
  --apply     PUT the protection settings to GitHub. Requires gh admin auth.

Environment:
  BRANCH      Branch to protect (default: Master).
USAGE
}

while (($# > 0)); do
  case "$1" in
    --dry-run)
      [[ -z "$mode" ]] || { echo "choose exactly one of --dry-run or --apply" >&2; exit 2; }
      mode=dry-run
      ;;
    --apply)
      [[ -z "$mode" ]] || { echo "choose exactly one of --dry-run or --apply" >&2; exit 2; }
      mode=apply
      ;;
    -h | --help)
      usage
      exit 0
      ;;
    *)
      echo "unknown argument: $1" >&2
      usage >&2
      exit 2
      ;;
  esac
  shift
done

if [[ -z "$mode" ]]; then
  echo "refusing to modify branch protection without --apply; run --dry-run to preview" >&2
  usage >&2
  exit 2
fi

payload=$(
  cat <<'JSON'
{
  "required_status_checks": {
    "strict": true,
    "contexts": [
      "test",
      "frontend",
      "migrations",
      "docker",
      "e2e",
      "audit"
    ]
  },
  "enforce_admins": false,
  "required_pull_request_reviews": null,
  "restrictions": null,
  "allow_force_pushes": false,
  "allow_deletions": false
}
JSON
)

if [[ "$mode" == "dry-run" ]]; then
  printf '%s\n' "$payload"
  exit 0
fi

if ! command -v gh >/dev/null 2>&1; then
  echo "gh is required to apply branch protection" >&2
  exit 1
fi

echo "applying branch protection to ${branch}" >&2
gh api \
  --method PUT \
  "repos/:owner/:repo/branches/${branch}/protection" \
  --input - <<<"$payload"
