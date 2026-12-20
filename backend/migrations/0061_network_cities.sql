-- Wave 6 T3: Europe-wide geography reference schema (countries, cities,
-- external source mappings, and urban/administrative boundaries).
--
-- * `geo_countries` is the closed 50-country seed for the European scope
--   (`EU`, `EEA`, or `OTHER_EUROPE`). Adding a country requires a migration;
--   `in_scope` defaults to true and all 50 rows are seeded in scope.
-- * `network_cities` stores public place names, approximate public location
--   points, optional population/year and timezone, plus source provenance.
--   `(source_key, external_id)` is unique per upstream source and
--   `(source_key, external_id)` external refs map upstream identifiers to the
--   canonical city row. No user names, contacts, addresses, or raw payloads
--   are stored.
-- * `network_city_external_refs` records allowlisted upstream mappings with
--   match method and confidence; it cascades when the canonical city is
--   deleted.
-- * `network_city_boundaries` stores MultiPolygon(4326) admin/urban/metro
--   boundaries with optional population/area and source provenance. The city
--   link is nullable and becomes NULL when the city is deleted.
--
-- Indexes: GiST on city location points and boundary MultiPolygons; country /
-- active, normalized name, source, and city lookup indexes. Both mutable city
-- tables use the shared `set_updated_at()` BEFORE UPDATE trigger.
--
-- Grants: `geo_countries`, `network_cities`, `network_city_external_refs`,
-- and `network_city_boundaries` are owner/CLI-written read-only reference
-- tables. `rf_api` and `rf_backup` receive SELECT only; `rf_ingestor`,
-- `rf_live`, `rf_watchdog`, `rf_maint`, `rf_bts_matcher`, and PUBLIC are
-- explicitly denied. The two bigserial sequences `network_cities_id_seq` and
-- `network_city_boundaries_id_seq` are reserved for owner/CLI writes plus the
-- deliberate backup dump grant: PUBLIC and every service role except
-- `rf_backup` (including read-only `rf_api`) are denied all sequence
-- privileges; `rf_backup` keeps only `USAGE, SELECT` for pg_dump sequence
-- state (never UPDATE and no table write grant). Role and sequence grants are
-- guarded by `pg_roles` because runtime roles may not exist yet on a
-- migration-only database; `scripts/bootstrap-db-roles.sh` converges the same
-- matrix and `scripts/check-db-roles.sh` asserts it.
--
-- Update `api_server::EXPECTED_SCHEMA_VERSION` to 61 in the same change.

CREATE TABLE geo_countries (
    code char(2) PRIMARY KEY,
    iso3 char(3) NOT NULL UNIQUE,
    name_pl text NOT NULL,
    name_en text NOT NULL,
    region text NOT NULL CHECK (region IN ('EU','EEA','OTHER_EUROPE')),
    eu_member boolean NOT NULL DEFAULT false,
    in_scope boolean NOT NULL DEFAULT true,
    created_at timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT geo_countries_code_chk CHECK (code ~ '^[A-Z]{2}$' AND iso3 ~ '^[A-Z]{3}$')
);
CREATE TABLE network_cities (
    id bigserial PRIMARY KEY,
    country_code char(2) NOT NULL REFERENCES geo_countries(code),
    city_key text NOT NULL UNIQUE,
    name text NOT NULL,
    normalized_name text NOT NULL,
    location geography(Point, 4326) NOT NULL,
    population integer,
    population_year smallint,
    timezone text,
    source_key text NOT NULL REFERENCES source_catalog(key),
    external_id text NOT NULL,
    fetched_at timestamptz NOT NULL DEFAULT now(),
    active boolean NOT NULL DEFAULT true,
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT network_cities_source_external_uq UNIQUE (source_key, external_id),
    CONSTRAINT network_cities_name_chk CHECK (btrim(name) <> '' AND btrim(normalized_name) <> ''),
    CONSTRAINT network_cities_city_key_chk CHECK (btrim(city_key) <> ''),
    CONSTRAINT network_cities_population_chk CHECK (population IS NULL OR population >= 0),
    CONSTRAINT network_cities_population_year_chk CHECK (population_year IS NULL OR population_year BETWEEN 1800 AND 2100)
);
CREATE INDEX network_cities_location_gist ON network_cities USING gist (location);
CREATE INDEX network_cities_country_idx ON network_cities (country_code, active);
CREATE INDEX network_cities_normalized_idx ON network_cities (normalized_name);
CREATE INDEX network_cities_source_idx ON network_cities (source_key);
CREATE TABLE network_city_external_refs (
    source_key text NOT NULL REFERENCES source_catalog(key),
    ref_type text NOT NULL CHECK (ref_type IN ('CITY','BOUNDARY','URBAN_AREA')),
    external_id text NOT NULL,
    city_id bigint NOT NULL REFERENCES network_cities(id) ON DELETE CASCADE,
    source_name text,
    matched_by text NOT NULL CHECK (matched_by IN ('PRIMARY','NAME_DISTANCE','ADMIN_CODE','MANUAL')),
    confidence text NOT NULL CHECK (confidence IN ('HIGH','MEDIUM','LOW')),
    fetched_at timestamptz NOT NULL DEFAULT now(),
    active boolean NOT NULL DEFAULT true,
    PRIMARY KEY (source_key, ref_type, external_id)
);
CREATE INDEX network_city_external_refs_city_idx ON network_city_external_refs (city_id);
CREATE TABLE network_city_boundaries (
    id bigserial PRIMARY KEY,
    city_id bigint REFERENCES network_cities(id) ON DELETE SET NULL,
    source_key text NOT NULL REFERENCES source_catalog(key),
    external_id text NOT NULL,
    boundary_type text NOT NULL CHECK (boundary_type IN ('ADMIN','URBAN_AREA','METRO','MUNICIPALITY')),
    name text NOT NULL,
    country_code char(2) NOT NULL REFERENCES geo_countries(code),
    admin_code text,
    nuts_code text,
    lau_code text,
    teryt_code text,
    population integer,
    area_km2 numeric(12,2),
    geom geometry(MultiPolygon, 4326) NOT NULL,
    fetched_at timestamptz NOT NULL DEFAULT now(),
    active boolean NOT NULL DEFAULT true,
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT network_city_boundaries_source_uq UNIQUE (source_key, external_id, boundary_type),
    CONSTRAINT network_city_boundaries_name_chk CHECK (btrim(name) <> ''),
    CONSTRAINT network_city_boundaries_population_chk CHECK (population IS NULL OR population >= 0),
    CONSTRAINT network_city_boundaries_area_chk CHECK (area_km2 IS NULL OR area_km2 >= 0)
);
CREATE INDEX network_city_boundaries_geom_gist ON network_city_boundaries USING gist (geom);
CREATE INDEX network_city_boundaries_city_idx ON network_city_boundaries (city_id);
CREATE INDEX network_city_boundaries_country_idx ON network_city_boundaries (country_code, boundary_type);
CREATE TRIGGER network_cities_set_updated_at BEFORE UPDATE ON network_cities
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
CREATE TRIGGER network_city_boundaries_set_updated_at BEFORE UPDATE ON network_city_boundaries
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
INSERT INTO geo_countries (code, iso3, name_pl, name_en, region, eu_member) VALUES
    ('AD','AND','Andora','Andorra','OTHER_EUROPE',false),
    ('AL','ALB','Albania','Albania','OTHER_EUROPE',false),
    ('AT','AUT','Austria','Austria','EU',true),
    ('AX','ALA','Wyspy Alandzkie','Åland Islands','EU',true),
    ('BA','BIH','Bośnia i Hercegowina','Bosnia and Herzegovina','OTHER_EUROPE',false),
    ('BE','BEL','Belgia','Belgium','EU',true),
    ('BG','BGR','Bułgaria','Bulgaria','EU',true),
    ('BY','BLR','Białoruś','Belarus','OTHER_EUROPE',false),
    ('CH','CHE','Szwajcaria','Switzerland','EEA',false),
    ('CY','CYP','Cypr','Cyprus','EU',true),
    ('CZ','CZE','Czechy','Czechia','EU',true),
    ('DE','DEU','Niemcy','Germany','EU',true),
    ('DK','DNK','Dania','Denmark','EU',true),
    ('EE','EST','Estonia','Estonia','EU',true),
    ('ES','ESP','Hiszpania','Spain','EU',true),
    ('FI','FIN','Finlandia','Finland','EU',true),
    ('FO','FRO','Wyspy Owcze','Faroe Islands','OTHER_EUROPE',false),
    ('FR','FRA','Francja','France','EU',true),
    ('GB','GBR','Wielka Brytania','United Kingdom','OTHER_EUROPE',false),
    ('GG','GGY','Guernsey','Guernsey','OTHER_EUROPE',false),
    ('GI','GIB','Gibraltar','Gibraltar','OTHER_EUROPE',false),
    ('GR','GRC','Grecja','Greece','EU',true),
    ('HR','HRV','Chorwacja','Croatia','EU',true),
    ('HU','HUN','Węgry','Hungary','EU',true),
    ('IE','IRL','Irlandia','Ireland','EU',true),
    ('IM','IMN','Wyspa Man','Isle of Man','OTHER_EUROPE',false),
    ('IS','ISL','Islandia','Iceland','EEA',false),
    ('IT','ITA','Włochy','Italy','EU',true),
    ('JE','JEY','Jersey','Jersey','OTHER_EUROPE',false),
    ('LI','LIE','Liechtenstein','Liechtenstein','EEA',false),
    ('LT','LTU','Litwa','Lithuania','EU',true),
    ('LU','LUX','Luksemburg','Luxembourg','EU',true),
    ('LV','LVA','Łotwa','Latvia','EU',true),
    ('MC','MCO','Monako','Monaco','OTHER_EUROPE',false),
    ('MD','MDA','Mołdawia','Moldova','OTHER_EUROPE',false),
    ('ME','MNE','Czarnogóra','Montenegro','OTHER_EUROPE',false),
    ('MK','MKD','Macedonia Północna','North Macedonia','OTHER_EUROPE',false),
    ('MT','MLT','Malta','Malta','EU',true),
    ('NL','NLD','Holandia','Netherlands','EU',true),
    ('NO','NOR','Norwegia','Norway','EEA',false),
    ('PL','POL','Polska','Poland','EU',true),
    ('PT','PRT','Portugalia','Portugal','EU',true),
    ('RO','ROU','Rumunia','Romania','EU',true),
    ('RS','SRB','Serbia','Serbia','OTHER_EUROPE',false),
    ('SE','SWE','Szwecja','Sweden','EU',true),
    ('SI','SVN','Słowenia','Slovenia','EU',true),
    ('SK','SVK','Słowacja','Slovakia','EU',true),
    ('SM','SMR','San Marino','San Marino','OTHER_EUROPE',false),
    ('UA','UKR','Ukraina','Ukraine','OTHER_EUROPE',false),
    ('VA','VAT','Watykan','Holy See','OTHER_EUROPE',false);

REVOKE ALL ON TABLE
    geo_countries,
    network_cities,
    network_city_external_refs,
    network_city_boundaries
FROM PUBLIC;

DO $$
DECLARE
    role_name text;
BEGIN
    IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'rf_api') THEN
        REVOKE ALL ON TABLE
            geo_countries,
            network_cities,
            network_city_external_refs,
            network_city_boundaries
        FROM rf_api;
        GRANT SELECT ON TABLE
            geo_countries,
            network_cities,
            network_city_external_refs,
            network_city_boundaries
        TO rf_api;
    END IF;

    IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'rf_backup') THEN
        REVOKE ALL ON TABLE
            geo_countries,
            network_cities,
            network_city_external_refs,
            network_city_boundaries
        FROM rf_backup;
        GRANT SELECT ON TABLE
            geo_countries,
            network_cities,
            network_city_external_refs,
            network_city_boundaries
        TO rf_backup;
    END IF;

    FOREACH role_name IN ARRAY ARRAY[
        'rf_ingestor',
        'rf_live',
        'rf_watchdog',
        'rf_maint',
        'rf_bts_matcher'
    ] LOOP
        IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = role_name) THEN
            EXECUTE format(
                'REVOKE ALL ON TABLE geo_countries, network_cities, '
                'network_city_external_refs, network_city_boundaries FROM %I',
                role_name
            );
        END IF;
    END LOOP;
END
$$;

-- 0061 bigserial sequences are reserved for owner/CLI writes plus the
-- deliberate backup dump grant. The read-only API and other runtime roles
-- must not allocate or inspect them; rf_backup keeps only `USAGE, SELECT`
-- for pg_dump sequence state (never UPDATE and no table write grant).
REVOKE ALL ON SEQUENCE
    network_cities_id_seq,
    network_city_boundaries_id_seq
FROM PUBLIC;

DO $$
DECLARE
    role_name text;
BEGIN
    IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'rf_api') THEN
        REVOKE ALL ON SEQUENCE
            network_cities_id_seq,
            network_city_boundaries_id_seq
        FROM rf_api;
    END IF;

    IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'rf_backup') THEN
        REVOKE ALL ON SEQUENCE
            network_cities_id_seq,
            network_city_boundaries_id_seq
        FROM rf_backup;
        GRANT USAGE, SELECT ON SEQUENCE
            network_cities_id_seq,
            network_city_boundaries_id_seq
        TO rf_backup;
    END IF;

    FOREACH role_name IN ARRAY ARRAY[
        'rf_ingestor',
        'rf_live',
        'rf_watchdog',
        'rf_maint',
        'rf_bts_matcher'
    ] LOOP
        IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = role_name) THEN
            EXECUTE format(
                'REVOKE ALL ON SEQUENCE network_cities_id_seq, '
                'network_city_boundaries_id_seq FROM %I',
                role_name
            );
        END IF;
    END LOOP;
END
$$;
