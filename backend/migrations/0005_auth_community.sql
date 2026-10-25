-- Auth, community, and watchdog tables (Task 6).
-- users/sessions hold authentication state; community_reports and report_votes
-- hold moderated community submissions; watchdogs hold notification targets.
-- No indexes here; indexes and updated_at triggers live in
-- 0006_indexes_triggers.sql.

CREATE TABLE users (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    username varchar(50) NOT NULL,
    password_hash text NOT NULL,
    role varchar(20) NOT NULL DEFAULT 'user',
    is_active boolean NOT NULL DEFAULT true,
    last_login_at timestamptz,
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT users_username_uq UNIQUE (username),
    CONSTRAINT users_role_chk CHECK (role IN ('admin', 'user'))
);

CREATE TABLE sessions (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    user_id uuid NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    token_hash char(64) NOT NULL,
    expires_at timestamptz NOT NULL,
    ip_hash char(64),
    user_agent text,
    created_at timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT sessions_token_hash_uq UNIQUE (token_hash)
);

CREATE TABLE community_reports (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    station_id uuid REFERENCES stations (id) ON DELETE CASCADE,
    user_id uuid REFERENCES users (id) ON DELETE SET NULL,
    report_type varchar(30) NOT NULL,
    freq_tx_hz bigint,
    location geography(Point, 4326),
    reported_ctcss numeric(5, 1),
    reported_dcs int,
    reported_dmr_cc smallint,
    description text NOT NULL,
    event_name varchar(150),
    event_valid_until timestamptz,
    upvotes int NOT NULL DEFAULT 0,
    downvotes int NOT NULL DEFAULT 0,
    moderation_status varchar(20) NOT NULL DEFAULT 'PENDING',
    moderator_note text,
    reporter_hash char(64),
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT community_reports_type_chk CHECK (
        report_type IN (
            'ACTIVE_CONFIRM', 'DEAD_REPORT', 'SUBTONE_SUGGESTION',
            'NEW_UNLICENSED', 'OTHER'
        )
    ),
    CONSTRAINT community_reports_moderation_chk
        CHECK (moderation_status IN ('PENDING', 'APPROVED', 'REJECTED')),
    CONSTRAINT community_reports_target_chk
        CHECK (station_id IS NOT NULL OR freq_tx_hz IS NOT NULL OR location IS NOT NULL),
    CONSTRAINT community_reports_freq_chk
        CHECK (freq_tx_hz IS NULL OR freq_tx_hz > 0),
    CONSTRAINT community_reports_votes_chk
        CHECK (upvotes >= 0 AND downvotes >= 0)
);

CREATE TABLE report_votes (
    report_id uuid NOT NULL REFERENCES community_reports (id) ON DELETE CASCADE,
    user_id uuid NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    value smallint NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (report_id, user_id),
    CONSTRAINT report_votes_value_chk CHECK (value IN (-1, 1))
);

CREATE TABLE watchdogs (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    channel_type varchar(20) NOT NULL,
    target_endpoint text NOT NULL,
    center_point geography(Point, 4326),
    radius_meters int,
    teryt_code varchar(10),
    freq_min_hz bigint,
    freq_max_hz bigint,
    is_active boolean NOT NULL DEFAULT true,
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT watchdogs_channel_type_chk
        CHECK (channel_type IN ('DISCORD_WEBHOOK', 'TELEGRAM', 'WEBPUSH')),
    CONSTRAINT watchdogs_target_chk
        CHECK (center_point IS NOT NULL OR teryt_code IS NOT NULL OR freq_min_hz IS NOT NULL),
    CONSTRAINT watchdogs_freq_chk
        CHECK (freq_min_hz IS NULL OR freq_max_hz IS NULL OR freq_min_hz <= freq_max_hz),
    CONSTRAINT watchdogs_radius_chk
        CHECK (radius_meters IS NULL OR radius_meters > 0)
);
