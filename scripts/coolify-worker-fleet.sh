#!/usr/bin/env bash
# Update and redeploy the worker-runtime fleet in Coolify.
#
# Every worker source stays a separate Coolify application/container. This
# script only removes the manual 38-app loop: it discovers applications whose
# Docker image is the shared worker-runtime image, patches the immutable tag,
# triggers each deployment, waits for it, and reports failures without leaving
# the remaining workers half-updated.
#
# Required environment:
#   COOLIFY_BASE_URL        Coolify origin, for example https://coolify.example.com
#   COOLIFY_API_TOKEN       token with read/update/deploy permission
#   IMAGE_TAG               immutable tag, sha-<full-commit>
#
# Optional environment:
#   COOLIFY_WORKER_IMAGE            default: worker-runtime
#   COOLIFY_WORKER_TIMEOUT_SECS     default: 900
#   COOLIFY_WORKER_POLL_SECS        default: 5
#
# Usage:
#   scripts/coolify-worker-fleet.sh --status
#   scripts/coolify-worker-fleet.sh --dry-run
#   scripts/coolify-worker-fleet.sh --only rf-opencellid-worker,rf-c13-atlas-worker
#   scripts/coolify-worker-fleet.sh
#
# The script is sequential by design: one failed worker must not produce a
# thundering herd of restarts, and a deploy of one source must not restart the
# others. It exits non-zero if any worker failed, but still attempts every
# selected worker.
set -euo pipefail

BASE_URL="${COOLIFY_BASE_URL:-}"
BASE_URL="${BASE_URL%/}"
API_TOKEN="${COOLIFY_API_TOKEN:-}"
IMAGE_TAG_VALUE="${IMAGE_TAG:-}"
WORKER_IMAGE="${COOLIFY_WORKER_IMAGE:-worker-runtime}"
TIMEOUT_SECS="${COOLIFY_WORKER_TIMEOUT_SECS:-900}"
POLL_SECS="${COOLIFY_WORKER_POLL_SECS:-5}"

MODE="deploy"
ONLY=""
TMP_DIR=""
BODY_FILE=""
STATUS=""
DEPLOYMENT_UUID=""
FAILURES=0

usage() {
    cat <<'EOF'
Usage: scripts/coolify-worker-fleet.sh [--status|--dry-run] [--only names]

--status   List discovered worker apps, current tag and status. No changes.
--dry-run  List the PATCH/DEPLOY actions without touching Coolify.
--only     Comma-separated app names or UUIDs. Default: every worker-runtime app.

Environment: COOLIFY_BASE_URL, COOLIFY_API_TOKEN, IMAGE_TAG (required for
deploy/dry-run), COOLIFY_WORKER_IMAGE (default worker-runtime).
EOF
}

log() {
    printf '%s\n' "$*"
}

fail() {
    printf 'ERROR: %s\n' "$*" >&2
    exit 1
}

cleanup() {
    if [[ -n "$TMP_DIR" && -d "$TMP_DIR" ]]; then
        rm -rf "$TMP_DIR"
    fi
}
trap cleanup EXIT

parse_args() {
    while (($# > 0)); do
        case "$1" in
            --status) MODE="status" ;;
            --dry-run) MODE="dry-run" ;;
            --only)
                [[ $# -ge 2 ]] || fail "--only requires a value"
                ONLY="$2"
                shift
                ;;
            -h | --help) usage; exit 0 ;;
            *) fail "unknown argument: $1" ;;
        esac
        shift
    done
}

require_env() {
    [[ -n "$BASE_URL" ]] || fail "COOLIFY_BASE_URL is required"
    [[ "$BASE_URL" =~ ^https?://[^[:space:]]+$ ]] || fail "COOLIFY_BASE_URL must be an http(s) URL"
    [[ -n "$API_TOKEN" ]] || fail "COOLIFY_API_TOKEN is required"
    if [[ "$MODE" != "status" ]]; then
        [[ -n "$IMAGE_TAG_VALUE" ]] || fail "IMAGE_TAG is required for $MODE"
    fi
    [[ "$TIMEOUT_SECS" =~ ^[0-9]+$ ]] || fail "COOLIFY_WORKER_TIMEOUT_SECS must be an integer"
    [[ "$POLL_SECS" =~ ^[0-9]+$ ]] || fail "COOLIFY_WORKER_POLL_SECS must be an integer"
}

request_api() {
    local method="$1" url="$2" data="${3:-}"
    local -a args=(
        --silent --show-error --max-time 30
        --output "$BODY_FILE" --write-out '%{http_code}'
        --request "$method"
        --header "Authorization: Bearer ${API_TOKEN}"
        --header 'Accept: application/json'
    )

    if [[ -n "$data" ]]; then
        args+=(--header 'Content-Type: application/json' --data "$data")
    fi

    STATUS=$(curl "${args[@]}" "$url") || return 1
}

expect_2xx() {
    local what="$1"
    if [[ ! "$STATUS" =~ ^2[0-9][0-9]$ ]]; then
        printf 'ERROR: %s returned HTTP %s: %s\n' \
            "$what" "$STATUS" "$(head -c 1000 "$BODY_FILE" 2>/dev/null || true)" >&2
        return 1
    fi
}

json() {
    jq -e . "$BODY_FILE" >/dev/null 2>&1 || fail "response is not valid JSON"
}

selected() {
    local name="$1" uuid="$2"
    [[ -z "$ONLY" ]] && return 0
    local item
    IFS=',' read -r -a items <<<"$ONLY"
    for item in "${items[@]}"; do
        item="${item//[[:space:]]/}"
        [[ -z "$item" ]] && continue
        [[ "$item" == "$name" || "$item" == "$uuid" ]] && return 0
    done
    return 1
}

discover() {
    local list_url="${BASE_URL}/api/v1/applications?per_page=100"
    local list_file="$TMP_DIR/applications.tsv"
    local workers_file="$TMP_DIR/workers.tsv"
    local uuid name detail_url image tag state

    printf 'GET %s\n' "$list_url" >&2
    request_api GET "$list_url" || fail "GET applications failed"
    expect_2xx "GET applications" || exit 1
    json
    jq -r '
        (if type == "array" then . else (.data // []) end)
        | .[]
        | [(.uuid // ""), (.name // "<unnamed>")]
        | @tsv
    ' "$BODY_FILE" >"$list_file"
    : >"$workers_file"

    while IFS=$'\t' read -r uuid name; do
        [[ -n "$uuid" ]] || continue
        detail_url="${BASE_URL}/api/v1/applications/${uuid}"
        request_api GET "$detail_url" || fail "GET application ${uuid} failed"
        expect_2xx "GET application ${uuid}" || exit 1
        json
        image=$(jq -r '.docker_registry_image_name // ""' "$BODY_FILE")
        if [[ "$image" != */"$WORKER_IMAGE" ]]; then
            continue
        fi
        tag=$(jq -r '.docker_registry_image_tag // ""' "$BODY_FILE")
        state=$(jq -r '.status // "unknown"' "$BODY_FILE")
        printf '%s\t%s\t%s\t%s\t%s\n' \
            "$uuid" "$name" "$image" "$tag" "$state" >>"$workers_file"
    done <"$list_file"

    sort -t $'\t' -k2,2 "$workers_file"
}

patch_target() {
    local uuid="$1"
    local url="${BASE_URL}/api/v1/applications/${uuid}"
    local payload

    payload=$(jq -nc --arg tag "$IMAGE_TAG_VALUE" '{docker_registry_image_tag: $tag}')
    log "  PATCH ${url} docker_registry_image_tag=${IMAGE_TAG_VALUE}"
    request_api PATCH "$url" "$payload" || fail "PATCH ${uuid} failed"
    expect_2xx "PATCH ${uuid}" || return 1
}

trigger_deploy() {
    local uuid="$1"
    local url="${BASE_URL}/api/v1/deploy?uuid=${uuid}"

    log "  DEPLOY ${url}"
    # Coolify 4.7.x changed the deploy endpoint from GET to POST.
    request_api POST "$url" '{}' || fail "deploy ${uuid} failed"
    expect_2xx "deploy ${uuid}" || return 1
    json
    DEPLOYMENT_UUID=$(jq -r '
        if type == "object" then
            ((.deployments // []) | if type == "array" then (.[0].deployment_uuid // empty) else empty end)
            // .deployment_uuid // .uuid // empty
        elif type == "array" then
            (.[0] | if type == "object" then (.deployment_uuid // empty) else . end) // empty
        else empty end
    ' "$BODY_FILE")
    [[ -n "$DEPLOYMENT_UUID" ]] || {
        printf 'ERROR: deploy %s returned no deployment UUID\n' "$uuid" >&2
        return 1
    }
}

wait_for_deployment() {
    local name="$1" deployment_uuid="$2"
    local url="${BASE_URL}/api/v1/deployments/${deployment_uuid}"
    local deadline=$((SECONDS + TIMEOUT_SECS))
    local status="" last=""

    while ((SECONDS < deadline)); do
        request_api GET "$url" || fail "GET deployment ${deployment_uuid} failed"
        expect_2xx "GET deployment ${deployment_uuid}" || return 1
        json
        status=$(jq -r '.status // .deployment.status // empty' "$BODY_FILE")
        case "$status" in
            finished | success | succeeded)
                log "  ${name}: ${status}"
                return 0
                ;;
            failed | cancelled | cancelled-by-user | error) return 1 ;;
            skipped) return 1 ;;
        esac
        if [[ "$status" != "$last" ]]; then
            log "  ${name}: ${status:-unknown}"
            last="$status"
        fi
        sleep "$POLL_SECS"
    done
    printf 'ERROR: %s deployment %s timed out\n' "$name" "$deployment_uuid" >&2
    return 1
}

main() {
    parse_args "$@"
    require_env
    TMP_DIR=$(mktemp -d "${TMPDIR:-/tmp}/rf-worker-fleet.XXXXXX")
    BODY_FILE="$TMP_DIR/response.json"

    local rows
    rows=$(discover) || exit 1

    if [[ "$MODE" == "status" ]]; then
        printf '%-36s %-12s %s\n' "WORKER" "TAG" "STATUS"
        while IFS=$'\t' read -r uuid name _image tag state; do
            selected "$name" "$uuid" || continue
            printf '%-36s %-12s %s\n' "$name" "${tag:-<none>}" "$state"
        done <<<"$rows"
        return 0
    fi

    local count=0
    while IFS=$'\t' read -r uuid name _image tag state; do
        [[ -n "$uuid" ]] || continue
        selected "$name" "$uuid" || continue
        count=$((count + 1))
        log ""
        log "== ${name} (${tag:-<none>} -> ${IMAGE_TAG_VALUE:-<dry-run>}) =="
        if [[ "$MODE" == "dry-run" ]]; then
            log "  would patch ${uuid} and deploy ${name}"
            continue
        fi
        if ! patch_target "$uuid"; then
            FAILURES=$((FAILURES + 1))
            continue
        fi
        if ! trigger_deploy "$uuid"; then
            FAILURES=$((FAILURES + 1))
            continue
        fi
        if ! wait_for_deployment "$name" "$DEPLOYMENT_UUID"; then
            FAILURES=$((FAILURES + 1))
            continue
        fi
    done <<<"$rows"

    ((count > 0)) || fail "no worker-runtime applications matched"
    log ""
    if ((FAILURES > 0)); then
        fail "${FAILURES} worker deployment(s) failed; successful workers stay updated"
    fi
    log "worker fleet updated: ${count} application(s)"
}

main "$@"
