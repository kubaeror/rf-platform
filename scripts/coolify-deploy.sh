#!/usr/bin/env bash
# Deploy the CI-built first-party images to Coolify.
#
# Coolify only receives an image tag update and a deploy trigger; it never
# builds from Git. The ordered apps are migrate, api, frontend, live-workers,
# and watchdog. Ingestor and backup are image-only resources: when their
# optional UUIDs are set, only their image tags are patched and they are not
# deployed.
#
# The migrate app must return a deployment UUID: its success is not inferred
# from application status. The API /ready check is the schema gate, and if the
# API deploy or /ready check fails the script restores the API's previous image
# tag when one was recorded.
#
# Required environment:
#   COOLIFY_BASE_URL               Coolify origin, for example https://coolify.example.com
#   COOLIFY_API_TOKEN              Coolify API token with deploy/update permission
#   IMAGE_TAG                      immutable tag, sha-<full-commit>
#   GHCR_IMAGE_PREFIX              for example ghcr.io/kubaeror/rf-platform
#   COOLIFY_APP_MIGRATE_UUID
#   COOLIFY_APP_API_UUID
#   COOLIFY_APP_FRONTEND_UUID
#   COOLIFY_APP_LIVE_WORKERS_UUID
#   COOLIFY_APP_WATCHDOG_UUID
#   API_PUBLIC_URL                 origin whose /ready endpoint is checked
#   FRONTEND_PUBLIC_URL            origin whose / endpoint is checked
#
# Optional environment:
#   COOLIFY_APP_INGESTOR_UUID      patch the image tag only; never deploy
#   COOLIFY_APP_BACKUP_UUID        patch the image tag only; never deploy
#   IMAGE_DIGEST_DIR               default: image-digests
#   COOLIFY_DEPLOY_TIMEOUT_SECS    default: 900 (15 minutes)
#   COOLIFY_POLL_INTERVAL_SECS     default: 5
#   COOLIFY_HEALTH_TIMEOUT_SECS    default: 120
#   COOLIFY_HEALTH_INTERVAL_SECS   default: 5
#
# Usage:
#   scripts/coolify-deploy.sh [--dry-run] [--skip-digest-verify]
#
# Digest verification reads image-digests/<image>.txt and compares the recorded
# digest with the registry using `docker buildx imagetools inspect`. If that
# verification is unavailable, the script fails unless --skip-digest-verify is
# passed after a manual check. --dry-run makes no network calls and does not
# require curl, jq, or docker, but it still requires every required environment
# variable and the digest fixture files; add --skip-digest-verify to omit the
# digest-file preflight.
#
# Dependencies: bash, curl, jq, and docker with the buildx plugin. The deploy
# jobs run on ubuntu-24.04, which supplies all of them.
set -euo pipefail

DRY_RUN=0
SKIP_DIGEST_VERIFY=0
TOTAL_APPS=5

IMAGE_DIGEST_DIR="${IMAGE_DIGEST_DIR:-image-digests}"
DEPLOY_TIMEOUT_SECS="${COOLIFY_DEPLOY_TIMEOUT_SECS:-900}"
POLL_INTERVAL_SECS="${COOLIFY_POLL_INTERVAL_SECS:-5}"
HEALTH_TIMEOUT_SECS="${COOLIFY_HEALTH_TIMEOUT_SECS:-120}"
HEALTH_INTERVAL_SECS="${COOLIFY_HEALTH_INTERVAL_SECS:-5}"

TMP_DIR=""
DEPLOYMENT_UUID=""
API_STATUS=""
API_BODY_FILE=""
PREVIOUS_API_IMAGE_NAME=""
PREVIOUS_API_IMAGE_TAG=""

log() {
    printf '%s\n' "$*"
}

fail() {
    printf 'ERROR: %s\n' "$*" >&2
    exit 1
}

usage() {
    cat <<'EOF'
Usage: scripts/coolify-deploy.sh [--dry-run] [--skip-digest-verify]

Deploy the ordered first-party Coolify applications from CI-built images.
The ordered apps are migrate, api, frontend, live-workers, and watchdog.
Ingestor and backup are patched only when their optional UUIDs are set.

Options:
  --dry-run             Print the PATCH, deploy, wait, and health actions
                        without making any network call. Still requires all
                        required environment variables and digest fixtures;
                        add --skip-digest-verify to omit the digest preflight.
  --skip-digest-verify  Do not compare image-digests/<image>.txt with the
                        registry. Use only after a manual digest check.
  -h, --help            Show this help.
EOF
}

parse_args() {
    while (($# > 0)); do
        case "$1" in
            --dry-run)
                DRY_RUN=1
                ;;
            --skip-digest-verify)
                SKIP_DIGEST_VERIFY=1
                ;;
            -h | --help)
                usage
                exit 0
                ;;
            *)
                fail "unknown argument: $1"
                ;;
        esac
        shift
    done
}

require_env() {
    local -a required=(
        COOLIFY_BASE_URL
        COOLIFY_API_TOKEN
        IMAGE_TAG
        GHCR_IMAGE_PREFIX
        COOLIFY_APP_MIGRATE_UUID
        COOLIFY_APP_API_UUID
        COOLIFY_APP_FRONTEND_UUID
        COOLIFY_APP_LIVE_WORKERS_UUID
        COOLIFY_APP_WATCHDOG_UUID
        API_PUBLIC_URL
        FRONTEND_PUBLIC_URL
    )
    local -a missing=()
    local name

    for name in "${required[@]}"; do
        if [[ -z "${!name:-}" ]]; then
            missing+=("$name")
        fi
    done
    if ((${#missing[@]} > 0)); then
        fail "missing required environment variables: ${missing[*]}"
    fi
}

validate_positive_int() {
    local name="$1" value="$2"

    if [[ ! "$value" =~ ^[1-9][0-9]*$ ]]; then
        fail "${name} must be a positive integer, got '${value}'"
    fi
}

validate_app_uuid() {
    local name="$1" value="$2"

    if [[ ! "$value" =~ ^[A-Za-z0-9_-]+$ ]]; then
        fail "${name} is not a valid Coolify application UUID"
    fi
}

validate_url() {
    local name="$1" value="$2"

    case "$value" in
        http://* | https://*) ;;
        *) fail "${name} must start with http:// or https://" ;;
    esac
}

validate_config() {
    COOLIFY_BASE_URL="${COOLIFY_BASE_URL%/}"
    GHCR_IMAGE_PREFIX="${GHCR_IMAGE_PREFIX%/}"
    API_PUBLIC_URL="${API_PUBLIC_URL%/}"
    FRONTEND_PUBLIC_URL="${FRONTEND_PUBLIC_URL%/}"

    if [[ ! "$IMAGE_TAG" =~ ^sha-[0-9a-f]{40}$ ]]; then
        fail "IMAGE_TAG must be sha-<full 40-character commit SHA>, got '${IMAGE_TAG}'"
    fi
    if [[ ! "$GHCR_IMAGE_PREFIX" =~ ^[a-z0-9][a-z0-9._/-]*$ ]]; then
        fail "GHCR_IMAGE_PREFIX must be a lowercase registry/repository prefix"
    fi
    if [[ ! "$IMAGE_DIGEST_DIR" =~ ^[A-Za-z0-9._/-]+$ ]]; then
        fail "IMAGE_DIGEST_DIR contains unsupported characters"
    fi

    validate_url COOLIFY_BASE_URL "$COOLIFY_BASE_URL"
    validate_url API_PUBLIC_URL "$API_PUBLIC_URL"
    validate_url FRONTEND_PUBLIC_URL "$FRONTEND_PUBLIC_URL"
    validate_positive_int COOLIFY_DEPLOY_TIMEOUT_SECS "$DEPLOY_TIMEOUT_SECS"
    validate_positive_int COOLIFY_POLL_INTERVAL_SECS "$POLL_INTERVAL_SECS"
    validate_positive_int COOLIFY_HEALTH_TIMEOUT_SECS "$HEALTH_TIMEOUT_SECS"
    validate_positive_int COOLIFY_HEALTH_INTERVAL_SECS "$HEALTH_INTERVAL_SECS"

    for name in \
        COOLIFY_APP_MIGRATE_UUID \
        COOLIFY_APP_API_UUID \
        COOLIFY_APP_FRONTEND_UUID \
        COOLIFY_APP_LIVE_WORKERS_UUID \
        COOLIFY_APP_WATCHDOG_UUID; do
        validate_app_uuid "$name" "${!name}"
    done
    for name in COOLIFY_APP_INGESTOR_UUID COOLIFY_APP_BACKUP_UUID; do
        if [[ -n "${!name:-}" ]]; then
            validate_app_uuid "$name" "${!name}"
        fi
    done
}

require_commands() {
    local command_name

    for command_name in curl jq; do
        if ! command -v "$command_name" >/dev/null 2>&1; then
            fail "${command_name} is required; install it or run with --dry-run"
        fi
    done
}

setup_tmp() {
    TMP_DIR=$(mktemp -d "${TMPDIR:-/tmp}/rf-coolify-deploy.XXXXXX")
    trap 'rm -rf "$TMP_DIR"' EXIT
}

# Run curl and write the response body to $3. The HTTP status is printed on
# stdout. The Authorization header is never echoed and the token is never put in
# a URL or a log line.
http_request() {
    local method="$1" url="$2" body_file="$3" data="${4-}"
    local -a args=(
        --silent
        --show-error
        --max-time 60
        --output "$body_file"
        --write-out '%{http_code}'
        --request "$method"
        --header "Authorization: Bearer ${COOLIFY_API_TOKEN}"
        --header 'Accept: application/json'
    )

    if [[ -n "$data" ]]; then
        args+=(--header 'Content-Type: application/json' --data "$data")
    fi
    args+=("$url")
    curl "${args[@]}"
}

# Sets API_STATUS and API_BODY_FILE for the caller.
request_api() {
    local method="$1" url="$2" data="${3-}"

    API_BODY_FILE=$(mktemp "$TMP_DIR/response.XXXXXX")
    API_STATUS=""
    if ! API_STATUS=$(http_request "$method" "$url" "$API_BODY_FILE" "$data"); then
        fail "${method} ${url} failed before receiving an HTTP response"
    fi
}

expect_2xx() {
    local what="$1" body

    if [[ ! "$API_STATUS" =~ ^2[0-9][0-9]$ ]]; then
        body=$(head -c 2000 "$API_BODY_FILE" 2>/dev/null || true)
        fail "${what} returned HTTP ${API_STATUS}: ${body}"
    fi
}

validate_json_response() {
    local what="$1"

    if ! jq -e . "$API_BODY_FILE" >/dev/null 2>&1; then
        fail "${what} did not return valid JSON"
    fi
}

patch_application_image() {
    local name="$1" uuid="$2" image="$3" tag="$4"
    local url="${COOLIFY_BASE_URL}/api/v1/applications/${uuid}"
    local payload

    if ((DRY_RUN)); then
        log "PATCH ${url} docker_registry_image_name=${image:-<unchanged>} docker_registry_image_tag=${tag} (dry-run: would patch)"
        return 0
    fi

    log "PATCH ${url} docker_registry_image_name=${image:-<unchanged>} docker_registry_image_tag=${tag}"
    if [[ -n "$image" ]]; then
        payload=$(jq -nc --arg image "$image" --arg tag "$tag" \
            '{docker_registry_image_name: $image, docker_registry_image_tag: $tag}')
    else
        payload=$(jq -nc --arg tag "$tag" \
            '{docker_registry_image_tag: $tag}')
    fi
    request_api PATCH "$url" "$payload"
    expect_2xx "PATCH ${name} (${uuid})"
}

patch_application() {
    patch_application_image "$1" "$2" "$3" "$IMAGE_TAG"
}

trigger_deploy() {
    local name="$1" uuid="$2"
    local url="${COOLIFY_BASE_URL}/api/v1/deploy?uuid=${uuid}"

    DEPLOYMENT_UUID=""
    if ((DRY_RUN)); then
        log "DEPLOY ${url} (dry-run: would deploy)"
        return 0
    fi
    log "DEPLOY ${url}"
    request_api GET "$url"
    expect_2xx "deploy trigger for ${name} (${uuid})"
    validate_json_response "deploy trigger for ${name} (${uuid})"

    # Coolify returns {"deployments":[{"deployment_uuid":"..."}]}. Accept the
    # object and array shapes older/newer API versions have used as well.
    DEPLOYMENT_UUID=$(jq -r '
        if type == "object" then
            ((.deployments // [])
                | if type == "array" then (.[0].deployment_uuid // empty) else empty end)
            // .deployment_uuid
            // .uuid
            // empty
        elif type == "array" then
            (.[0] | if type == "object" then (.deployment_uuid // empty) else . end)
            // empty
        else
            empty
        end
    ' "$API_BODY_FILE")

    if [[ -n "$DEPLOYMENT_UUID" ]]; then
        if [[ ! "$DEPLOYMENT_UUID" =~ ^[A-Za-z0-9_-]+$ ]]; then
            fail "deploy trigger for ${name} returned an invalid deployment UUID"
        fi
        log "  deployment=${DEPLOYMENT_UUID}"
    else
        log "  no deployment UUID returned"
    fi
}

capture_previous_api_image() {
    local url="${COOLIFY_BASE_URL}/api/v1/applications/${COOLIFY_APP_API_UUID}"

    PREVIOUS_API_IMAGE_NAME=""
    PREVIOUS_API_IMAGE_TAG=""
    if ((DRY_RUN)); then
        log "READ ${url} (dry-run: previous API image is not read)"
        return 0
    fi

    log "READ ${url} (previous API image)"
    request_api GET "$url"
    expect_2xx "GET application api (${COOLIFY_APP_API_UUID})"
    validate_json_response "application api (${COOLIFY_APP_API_UUID})"

    PREVIOUS_API_IMAGE_NAME=$(jq -r '.docker_registry_image_name // empty' "$API_BODY_FILE")
    PREVIOUS_API_IMAGE_TAG=$(jq -r '.docker_registry_image_tag // empty' "$API_BODY_FILE")
    if [[ -n "$PREVIOUS_API_IMAGE_TAG" ]]; then
        log "  previous api image: ${PREVIOUS_API_IMAGE_NAME:-<unchanged image>}:${PREVIOUS_API_IMAGE_TAG}"
    else
        log "  no previous api image tag recorded; rollback will require manual action"
    fi
}

rollback_api() {
    local reason="$1"

    log ""
    log "ROLLBACK api: ${reason}"
    if [[ -z "$PREVIOUS_API_IMAGE_TAG" ]]; then
        log "ROLLBACK api: no previous docker_registry_image_tag recorded; manual rollback required"
        return 0
    fi

    log "ROLLBACK api: restoring ${PREVIOUS_API_IMAGE_NAME:-<unchanged image>}:${PREVIOUS_API_IMAGE_TAG}"
    if ! (
        patch_application_image api "$COOLIFY_APP_API_UUID" "$PREVIOUS_API_IMAGE_NAME" "$PREVIOUS_API_IMAGE_TAG"
        trigger_deploy api "$COOLIFY_APP_API_UUID"
        log "ROLLBACK api: previous image deployment triggered"
    ); then
        log "ROLLBACK api: rollback request failed; manual rollback required"
        return 0
    fi
}

wait_for_deployment() {
    local name="$1" deployment_uuid="$2"
    local url="${COOLIFY_BASE_URL}/api/v1/deployments/${deployment_uuid}"
    local deadline=$((SECONDS + DEPLOY_TIMEOUT_SECS))
    local status="" last_status="" remaining=""

    log "WAIT ${name}: deployment ${deployment_uuid} (timeout ${DEPLOY_TIMEOUT_SECS}s)"
    while ((SECONDS < deadline)); do
        request_api GET "$url"
        expect_2xx "GET deployment ${deployment_uuid}"
        validate_json_response "deployment ${deployment_uuid}"

        status=$(jq -r '.status // .deployment.status // empty' "$API_BODY_FILE")
        case "$status" in
            finished | success | succeeded)
                log "  ${name}: ${status}"
                return 0
                ;;
            failed | cancelled | cancelled-by-user | error)
                fail "${name}: deployment ${deployment_uuid} ${status}"
                ;;
            skipped)
                fail "${name}: deployment ${deployment_uuid} was skipped"
                ;;
        esac

        if [[ "$status" != "$last_status" ]]; then
            log "  ${name}: ${status:-unknown}"
            last_status="$status"
        fi

        remaining=$((deadline - SECONDS))
        if ((remaining > 0)); then
            if ((remaining < POLL_INTERVAL_SECS)); then
                sleep "$remaining"
            else
                sleep "$POLL_INTERVAL_SECS"
            fi
        fi
    done

    fail "${name}: deployment ${deployment_uuid} did not finish within ${DEPLOY_TIMEOUT_SECS}s (last status: ${last_status:-unknown})"
}

application_status_is_success() {
    local name="$1" status="$2"

    case "$status" in
        *exited:unhealthy*)
            fail "${name}: application status is ${status}"
            ;;
        running:healthy | running)
            log "  ${name}: ${status}"
            return 0
            ;;
        exited*)
            fail "${name}: application status is ${status}"
            ;;
    esac
    return 1
}

wait_for_application_status() {
    local name="$1" uuid="$2"
    local url="${COOLIFY_BASE_URL}/api/v1/applications/${uuid}"
    local deadline=$((SECONDS + DEPLOY_TIMEOUT_SECS))
    local status="" last_status="" remaining=""

    log "WAIT ${name}: application status (timeout ${DEPLOY_TIMEOUT_SECS}s)"
    while ((SECONDS < deadline)); do
        request_api GET "$url"
        expect_2xx "GET application ${name} (${uuid})"
        validate_json_response "application ${name} (${uuid})"

        status=$(jq -r '.status // empty' "$API_BODY_FILE")
        if application_status_is_success "$name" "$status"; then
            return 0
        fi

        if [[ "$status" != "$last_status" ]]; then
            log "  ${name}: ${status:-unknown}"
            last_status="$status"
        fi

        remaining=$((deadline - SECONDS))
        if ((remaining > 0)); then
            if ((remaining < POLL_INTERVAL_SECS)); then
                sleep "$remaining"
            else
                sleep "$POLL_INTERVAL_SECS"
            fi
        fi
    done

    fail "${name}: application did not reach a successful status within ${DEPLOY_TIMEOUT_SECS}s (last status: ${last_status:-unknown})"
}

wait_for_app() {
    local name="$1" uuid="$2" kind="$3"

    if ((DRY_RUN)); then
        if [[ "$kind" == "one-off" ]]; then
            log "WAIT ${name}: deployment (timeout ${DEPLOY_TIMEOUT_SECS}s)"
        else
            log "WAIT ${name}: deployment and application status (timeout ${DEPLOY_TIMEOUT_SECS}s)"
        fi
        return 0
    fi
    if [[ -n "$DEPLOYMENT_UUID" ]]; then
        wait_for_deployment "$name" "$DEPLOYMENT_UUID"
    elif [[ "$kind" == "one-off" ]]; then
        fail "${name}: no deployment UUID; refusing to use application status for a one-off"
    else
        wait_for_application_status "$name" "$uuid"
    fi
}

health_check() {
    local name="$1" url="$2"
    local deadline=$((SECONDS + HEALTH_TIMEOUT_SECS))
    local code="" last_code="" remaining=""

    log "HEALTH ${name}: GET ${url} (expect HTTP 200, timeout ${HEALTH_TIMEOUT_SECS}s)"
    if ((DRY_RUN)); then
        return 0
    fi

    while ((SECONDS < deadline)); do
        code=$(curl --silent --show-error --max-time 15 \
            --output /dev/null --write-out '%{http_code}' "$url" 2>/dev/null || true)
        if [[ "$code" == "200" ]]; then
            log "  ${name}: HTTP 200"
            return 0
        fi
        if [[ "$code" != "$last_code" ]]; then
            log "  ${name}: HTTP ${code:-000}"
            last_code="$code"
        fi

        remaining=$((deadline - SECONDS))
        if ((remaining > 0)); then
            if ((remaining < HEALTH_INTERVAL_SECS)); then
                sleep "$remaining"
            else
                sleep "$HEALTH_INTERVAL_SECS"
            fi
        fi
    done

    fail "${name}: ${url} did not return HTTP 200 within ${HEALTH_TIMEOUT_SECS}s (last: ${last_code:-000})"
}

deploy_app() {
    local step="$1" name="$2" uuid="$3" image="$4" kind="$5"

    log ""
    log "== [${step}/${TOTAL_APPS}] ${name} =="
    patch_application "$name" "$uuid" "$image"
    trigger_deploy "$name" "$uuid"
    if ((DRY_RUN == 0)) && [[ "$kind" == "one-off" && -z "$DEPLOYMENT_UUID" ]]; then
        fail "${name}: deploy trigger returned no deployment UUID; one-off deployments must not use application status"
    fi
    wait_for_app "$name" "$uuid" "$kind"
}

patch_image_only() {
    local name="$1" uuid="$2" image="$3"

    if [[ -z "$uuid" ]]; then
        log ""
        log "SKIP ${name}: optional UUID is not set; image-only resource is not touched"
        return 0
    fi

    log ""
    log "== [image-only] ${name} =="
    patch_application "$name" "$uuid" "$image"
    if ((DRY_RUN)); then
        log "  ${name}: image tag would be patched; not deployed (dry-run)"
    else
        log "  ${name}: image tag patched; not deployed (run by the host scheduler)"
    fi
}

verify_digests() {
    local -a images=("$@")
    local image digest_file digest ref actual err

    if ((SKIP_DIGEST_VERIFY)); then
        log "SKIP digest verification: --skip-digest-verify was passed"
        return 0
    fi

    if ((DRY_RUN == 0)); then
        if ! command -v docker >/dev/null 2>&1; then
            fail "docker is required for digest verification; pass --skip-digest-verify only after a manual check"
        fi
        if ! docker buildx version >/dev/null 2>&1; then
            fail "docker buildx is required for digest verification; pass --skip-digest-verify only after a manual check"
        fi
    fi

    for image in "${images[@]}"; do
        digest_file="${IMAGE_DIGEST_DIR}/${image}.txt"
        if [[ ! -f "$digest_file" ]]; then
            fail "missing image digest file: ${digest_file}; download the image-digest-* artifacts or pass --skip-digest-verify"
        fi
        digest=$(tr -d '\r\n' <"$digest_file")
        if [[ ! "$digest" =~ ^sha256:[0-9a-f]{64}$ ]]; then
            fail "invalid image digest in ${digest_file}"
        fi
        ref="${GHCR_IMAGE_PREFIX}/${image}:${IMAGE_TAG}"

        if ((DRY_RUN)); then
            log "VERIFY (dry-run) ${ref} has digest ${digest}"
            continue
        fi

        log "VERIFY ${ref} has digest ${digest}"
        if ! actual=$(docker buildx imagetools inspect --format '{{json .Manifest}}' "$ref" \
            2>"$TMP_DIR/imagetools.err" | jq -r '.digest // empty' 2>/dev/null); then
            actual=""
        fi
        if [[ -z "$actual" ]]; then
            err=$(head -c 500 "$TMP_DIR/imagetools.err" 2>/dev/null || true)
            err="${err#ERROR: }"
            err="${err//$'\n'/ }"
            fail "cannot read the registry digest for ${ref}: ${err:-docker buildx imagetools inspect failed}; check GHCR credentials or pass --skip-digest-verify after a manual check"
        fi
        if [[ "$actual" != "$digest" ]]; then
            fail "digest mismatch for ${ref}: artifact records ${digest}, registry reports ${actual}"
        fi
        log "  ${image}: digest ok"
    done
}

main() {
    local -a images=(api frontend live-workers watchdog)

    parse_args "$@"
    require_env
    validate_config
    setup_tmp

    if ((DRY_RUN)); then
        log "DRY-RUN: no Coolify or registry calls will be made"
    else
        require_commands
        log "Deploying ${IMAGE_TAG} to ${COOLIFY_BASE_URL}"
    fi

    if [[ -n "${COOLIFY_APP_INGESTOR_UUID:-}" ]]; then
        images+=(ingestor)
    fi
    if [[ -n "${COOLIFY_APP_BACKUP_UUID:-}" ]]; then
        images+=(backup)
    fi

    verify_digests "${images[@]}"

    deploy_app 1 migrate "$COOLIFY_APP_MIGRATE_UUID" "${GHCR_IMAGE_PREFIX}/api" one-off
    capture_previous_api_image
    if ! (
        deploy_app 2 api "$COOLIFY_APP_API_UUID" "${GHCR_IMAGE_PREFIX}/api" service
        health_check api "${API_PUBLIC_URL}/ready"
    ); then
        rollback_api "API deployment or /ready failed"
        fail "API deployment or /ready failed; deploy stopped before frontend"
    fi
    deploy_app 3 frontend "$COOLIFY_APP_FRONTEND_UUID" "${GHCR_IMAGE_PREFIX}/frontend" service
    health_check frontend "${FRONTEND_PUBLIC_URL}/"
    deploy_app 4 live-workers "$COOLIFY_APP_LIVE_WORKERS_UUID" "${GHCR_IMAGE_PREFIX}/live-workers" service
    deploy_app 5 watchdog "$COOLIFY_APP_WATCHDOG_UUID" "${GHCR_IMAGE_PREFIX}/watchdog" service

    patch_image_only ingestor "${COOLIFY_APP_INGESTOR_UUID:-}" "${GHCR_IMAGE_PREFIX}/ingestor"
    patch_image_only backup "${COOLIFY_APP_BACKUP_UUID:-}" "${GHCR_IMAGE_PREFIX}/backup"

    log ""
    if ((DRY_RUN)); then
        log "Dry run complete: ${IMAGE_TAG}"
    else
        log "Deploy complete: ${IMAGE_TAG}"
    fi
}

main "$@"
