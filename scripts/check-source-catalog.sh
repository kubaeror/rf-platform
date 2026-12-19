#!/usr/bin/env bash
# Check source_catalog onboarding gates in the current database.
#
# Connection precedence: OWNER_DATABASE_URL (preferred), then DATABASE_URL.
# The URL is parsed by scripts/lib-db.sh and handed to psql through PG*
# environment variables only; it is never printed or placed in process
# arguments. Uses host psql when available, otherwise a pinned PostGIS
# container. The check reads catalog metadata only and never inspects secret
# values in the runtime environment.
# shellcheck disable=SC1091,SC2086,SC2154
set -euo pipefail

repo_root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
# shellcheck source=lib-db.sh
source "$repo_root/scripts/lib-db.sh"
require_python3 || exit 1

db_url="${OWNER_DATABASE_URL:-${DATABASE_URL:-}}"
if [[ -z "$db_url" ]]; then
  echo "OWNER_DATABASE_URL (preferred) or DATABASE_URL must be set" >&2
  exit 1
fi

if ! parse_database_url "$db_url" catalog; then
  exit 1
fi
export_pg_options catalog
if [[ -z "$catalog_USER" || -z "$catalog_PASSWORD" ]]; then
  echo "database URL must include a user and password" >&2
  exit 1
fi

psql_catalog() {
  if command -v psql >/dev/null 2>&1; then
    psql -X "$@"
  else
    docker run --rm -i --network host \
      -e PGHOST \
      -e PGPORT \
      -e PGDATABASE \
      -e PGUSER \
      -e PGPASSWORD \
      ${PGSSLMODE:+-e PGSSLMODE} \
      ${PGCONNECT_TIMEOUT:+-e PGCONNECT_TIMEOUT} \
      ${PGSSLROOTCERT:+-e PGSSLROOTCERT} \
      ${PGSSLCERT:+-e PGSSLCERT} \
      ${PGSSLKEY:+-e PGSSLKEY} \
      postgis/postgis:18-3.7 psql -X "$@"
  fi
}

if ! PGHOST="$catalog_HOST" PGPORT="$catalog_PORT" PGDATABASE="$catalog_DB" \
  PGUSER="$catalog_USER" PGPASSWORD="$catalog_PASSWORD" \
  psql_catalog -q -v ON_ERROR_STOP=1 <<'SQL'
DO $$
DECLARE
    whitespace_chars CONSTANT text := E' \t\n\r\f' || chr(11);
    src record;
    failures text[] := ARRAY[]::text[];
BEGIN
    FOR src IN
        SELECT key, name, category, license, attribution, terms_url,
               privacy_review, enabled, auth_mode, api_key_env,
               license_status, consent_required, consent_reference,
               consent_date
        FROM source_catalog
        ORDER BY key
    LOOP
        -- Historical seed exception: MESHTASTIC shipped enabled while its
        -- data licence was still pending. It is the only allowed enabled
        -- pending row, and only with its exact legacy licence/attribution
        -- values; do not copy this pattern for new sources.
        IF src.enabled
           AND src.license_status IS DISTINCT FROM 'approved'
           AND NOT (
               src.key = 'MESHTASTIC'
               AND src.license_status = 'pending'
               AND src.license = 'Public MQTT; no explicit data licence; MeshMap.net code AGPL-3.0'
               AND src.attribution = 'Meshtastic MQTT via MeshMap.net (https://meshmap.net/)'
           ) THEN
            failures := failures || format(
                'source %s: rule enabled_requires_approved: enabled source must have license_status = approved (found %s)',
                src.key, coalesce(src.license_status, '<null>')
            );
        END IF;

        IF src.license_status = 'pending'
           AND src.enabled
           AND NOT (
               src.key = 'MESHTASTIC'
               AND src.license = 'Public MQTT; no explicit data licence; MeshMap.net code AGPL-3.0'
               AND src.attribution = 'Meshtastic MQTT via MeshMap.net (https://meshmap.net/)'
           ) THEN
            failures := failures || format(
                'source %s: rule pending_must_be_disabled: pending source must have enabled = false',
                src.key
            );
        END IF;

        IF src.enabled
           AND (src.name IS NULL OR btrim(src.name, whitespace_chars) = '') THEN
            failures := failures || format(
                'source %s: rule enabled_requires_name: enabled source must have a non-empty name',
                src.key
            );
        END IF;

        -- Historical seed exceptions: these four rows predate the onboarding
        -- metadata gate and are pinned by check-schema/tests; do not copy this
        -- pattern for new sources. The exemption applies only to the exact
        -- legacy values (NULL licence; NULL attribution for the three live
        -- sources, or "Dane: BrandMeister" for the talkgroup source), not to
        -- changed or newly blank metadata on the same key.
        IF src.category NOT IN ('UKE_PL', 'UKE_OPEN_DATA')
           AND NOT (
               (
                   src.key IN ('BRANDMEISTER', 'FM_POLAND', 'SONDEHUB')
                   AND src.license IS NULL
                   AND src.attribution IS NULL
               )
               OR (
                   src.key = 'BRANDMEISTER_TALKGROUPS'
                   AND src.license IS NULL
                   AND src.attribution = 'Dane: BrandMeister'
               )
           ) THEN
            IF src.license IS NULL
               OR btrim(src.license, whitespace_chars) = '' THEN
                failures := failures || format(
                    'source %s: rule external_requires_license: category %s requires a non-empty license',
                    src.key, src.category
                );
            END IF;
            IF src.attribution IS NULL
               OR btrim(src.attribution, whitespace_chars) = '' THEN
                failures := failures || format(
                    'source %s: rule external_requires_attribution: category %s requires a non-empty attribution',
                    src.key, src.category
                );
            END IF;
        END IF;

        IF src.category = 'NETWORK_INFRA'
           AND (
               src.license IS NULL
               OR btrim(src.license, whitespace_chars) = ''
               OR src.attribution IS NULL
               OR btrim(src.attribution, whitespace_chars) = ''
               OR src.terms_url IS NULL
               OR btrim(src.terms_url, whitespace_chars) = ''
               OR src.privacy_review IS NULL
               OR btrim(src.privacy_review, whitespace_chars) = ''
           ) THEN
            failures := failures || format(
                'source %s: rule network_requires_license_attribution_terms_privacy: category NETWORK_INFRA requires non-empty license, attribution, terms_url, and privacy_review',
                src.key
            );
        END IF;

        IF src.license_status = 'approved'
           AND src.consent_required
           AND (
               src.consent_reference IS NULL
               OR btrim(src.consent_reference, whitespace_chars) = ''
               OR src.consent_date IS NULL
           ) THEN
            failures := failures || format(
                'source %s: rule consent_required_requires_reference_and_date: approved consent-required source must have non-empty consent_reference and consent_date',
                src.key
            );
        END IF;

        IF src.license_status = 'approved'
           AND src.auth_mode IN ('FREE_KEY', 'RESTRICTED', 'PAID')
           AND (src.api_key_env IS NULL
                OR btrim(src.api_key_env, whitespace_chars) = '') THEN
            failures := failures || format(
                'source %s: rule approved_key_source_requires_api_key_env: auth_mode %s requires a non-empty api_key_env (value is not inspected)',
                src.key, src.auth_mode
            );
        END IF;
    END LOOP;

    IF array_length(failures, 1) IS NOT NULL THEN
        RAISE EXCEPTION 'source catalog gate failed:%',
            E'\n' || array_to_string(failures, E'\n');
    END IF;
END
$$;
SQL
then
  exit 1
fi

echo "source catalog ok"
