-- SPDX-FileCopyrightText: Copyright Logically Magic Inc. <hello@logicallymagic.com>
-- SPDX-FileCopyrightText: Copyright Hamid Jahanzad <Hamid@Jahanzad.com>
-- SPDX-FileCopyrightText: Copyright Contributors to the Real8:Geo
-- SPDX-License-Identifier: Apache-2.0

-- Real8:Geo - schema `geo`: address digests, geocoded places, and the
-- coordinate index. Every row is tenant-isolated; one place exists per
-- (env_id, address_digest).

CREATE SCHEMA IF NOT EXISTS geo;

-- cube + earthdistance power the nearby point queries (`/v1/schools`,
-- `/v1/malls`). The bundled PostgreSQL image ships them; the guard keeps a
-- plain image without contrib from failing the whole migration - the nearby
-- reads then answer 422 with an explicit "extensions are required" message
-- instead of a bare SQL error.
--
-- SCHEMA public is explicit on purpose: the migration connection's
-- search_path starts at sys, so a bare CREATE EXTENSION lands the extension
-- there - invisible to the service role whose search_path is `geo, public`,
-- and every nearby query then fails as if the extension were missing.
DO $$
BEGIN
    CREATE EXTENSION IF NOT EXISTS cube SCHEMA public;
    CREATE EXTENSION IF NOT EXISTS earthdistance SCHEMA public;
    -- A prior apply may have installed them under the migration connection's
    -- first search_path schema (sys). Relocate so the service role, whose
    -- search_path is `geo, public`, resolves ll_to_earth / earth_distance.
    IF EXISTS (
        SELECT 1 FROM pg_extension
        WHERE extname = 'cube' AND extnamespace <> 'public'::regnamespace
    ) THEN
        ALTER EXTENSION cube SET SCHEMA public;
    END IF;
    IF EXISTS (
        SELECT 1 FROM pg_extension
        WHERE extname = 'earthdistance' AND extnamespace <> 'public'::regnamespace
    ) THEN
        ALTER EXTENSION earthdistance SET SCHEMA public;
    END IF;
EXCEPTION WHEN OTHERS THEN
    RAISE NOTICE 'cube/earthdistance unavailable - nearby queries disabled';
END $$;

CREATE TABLE IF NOT EXISTS geo.address_digests (
    env_id          UUID NOT NULL,
    digest          TEXT NOT NULL,
    address         TEXT NOT NULL,
    postal_code     TEXT,
    created_at      TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (env_id, digest)
);

CREATE TABLE IF NOT EXISTS geo.places (
    id              UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    env_id          UUID NOT NULL,
    address_digest  TEXT NOT NULL,
    address         TEXT NOT NULL,
    country         TEXT,
    province        TEXT,
    municipality    TEXT,
    postal_code     TEXT,
    latitude        DOUBLE PRECISION NOT NULL CHECK (latitude >= -90 AND latitude <= 90),
    longitude       DOUBLE PRECISION NOT NULL CHECK (longitude >= -180 AND longitude <= 180),
    geohash         TEXT NOT NULL,
    place_index     TEXT NOT NULL,
    created_at      TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at      TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (env_id, address_digest)
);
CREATE INDEX IF NOT EXISTS idx_geo_places_index ON geo.places (env_id, place_index);
CREATE INDEX IF NOT EXISTS idx_geo_places_geohash ON geo.places (env_id, geohash);

CREATE TABLE IF NOT EXISTS geo.place_listings (
    env_id          UUID NOT NULL,
    place_id        UUID NOT NULL REFERENCES geo.places (id) ON DELETE CASCADE,
    listing_id      UUID NOT NULL,
    listing_index   TEXT NOT NULL,
    created_at      TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (env_id, place_id, listing_id)
);
CREATE INDEX IF NOT EXISTS idx_geo_place_listings_listing
    ON geo.place_listings (env_id, listing_id);

ALTER TABLE geo.address_digests ENABLE ROW LEVEL SECURITY;
ALTER TABLE geo.address_digests FORCE ROW LEVEL SECURITY;
DROP POLICY IF EXISTS geo_address_digests_tenant ON geo.address_digests;
CREATE POLICY geo_address_digests_tenant ON geo.address_digests
    USING (sentin8_context_initialized() AND env_id = sentin8_current_env_id())
    WITH CHECK (sentin8_context_initialized() AND env_id = sentin8_current_env_id());

ALTER TABLE geo.places ENABLE ROW LEVEL SECURITY;
ALTER TABLE geo.places FORCE ROW LEVEL SECURITY;
DROP POLICY IF EXISTS geo_places_tenant ON geo.places;
CREATE POLICY geo_places_tenant ON geo.places
    USING (sentin8_context_initialized() AND env_id = sentin8_current_env_id())
    WITH CHECK (sentin8_context_initialized() AND env_id = sentin8_current_env_id());

ALTER TABLE geo.place_listings ENABLE ROW LEVEL SECURITY;
ALTER TABLE geo.place_listings FORCE ROW LEVEL SECURITY;
DROP POLICY IF EXISTS geo_place_listings_tenant ON geo.place_listings;
CREATE POLICY geo_place_listings_tenant ON geo.place_listings
    USING (sentin8_context_initialized() AND env_id = sentin8_current_env_id())
    WITH CHECK (sentin8_context_initialized() AND env_id = sentin8_current_env_id());

-- Local outbox (DBX producer path: row written in the same transaction as the
-- domain change; the shell's relay drains it to Sentin8:Bus).
CREATE TABLE IF NOT EXISTS geo.outbox (
    id                  UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    env_id              UUID NOT NULL,
    event_type          TEXT NOT NULL,
    stream_family       TEXT NOT NULL,
    payload             JSONB NOT NULL,
    publisher_id_token  TEXT,
    publisher_subject   TEXT,
    relayed             BOOLEAN NOT NULL DEFAULT false,
    relayed_at          TIMESTAMPTZ,
    relay_attempts      INTEGER NOT NULL DEFAULT 0,
    next_retry_at       TIMESTAMPTZ,
    created_at          TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX IF NOT EXISTS idx_geo_outbox_unrelayed
    ON geo.outbox (created_at) WHERE relayed = false;
ALTER TABLE geo.outbox ENABLE ROW LEVEL SECURITY;
ALTER TABLE geo.outbox FORCE ROW LEVEL SECURITY;
DROP POLICY IF EXISTS geo_outbox_select ON geo.outbox;
CREATE POLICY geo_outbox_select ON geo.outbox FOR SELECT
    USING (sentin8_context_initialized() AND env_id = sentin8_current_env_id());
DROP POLICY IF EXISTS geo_outbox_insert ON geo.outbox;
CREATE POLICY geo_outbox_insert ON geo.outbox FOR INSERT
    WITH CHECK (sentin8_context_initialized() AND env_id = sentin8_current_env_id());
DROP POLICY IF EXISTS geo_outbox_update ON geo.outbox;
CREATE POLICY geo_outbox_update ON geo.outbox FOR UPDATE
    USING (sentin8_context_initialized() AND env_id = sentin8_current_env_id());

CREATE OR REPLACE FUNCTION geo.geo_notify_outbox() RETURNS TRIGGER
LANGUAGE plpgsql AS $fn$
BEGIN
    PERFORM pg_notify('geo_outbox_changed', '');
    RETURN NEW;
END;
$fn$;
DROP TRIGGER IF EXISTS geo_outbox_notify ON geo.outbox;
CREATE TRIGGER geo_outbox_notify AFTER INSERT ON geo.outbox
    FOR EACH ROW EXECUTE FUNCTION geo.geo_notify_outbox();

-- Local audit spill journal (pushed to Sentin8:Sys by the shell).
CREATE TABLE IF NOT EXISTS geo.audit_journal (
    id              UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    env_id          UUID NOT NULL,
    action          TEXT NOT NULL,
    target_resource_type TEXT,
    target_resource_id    TEXT,
    actor_user_id   TEXT,
    actor_subject_type TEXT,
    severity        TEXT NOT NULL DEFAULT 'info',
    correlation_id  TEXT,
    before_state    JSONB,
    after_state     JSONB,
    details         JSONB,
    pushed          BOOLEAN NOT NULL DEFAULT false,
    pushed_at       TIMESTAMPTZ,
    created_at      TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX IF NOT EXISTS idx_geo_audit_journal_unpushed
    ON geo.audit_journal (created_at) WHERE pushed = false;
ALTER TABLE geo.audit_journal ENABLE ROW LEVEL SECURITY;
ALTER TABLE geo.audit_journal FORCE ROW LEVEL SECURITY;
DROP POLICY IF EXISTS geo_audit_journal_dml ON geo.audit_journal;
CREATE POLICY geo_audit_journal_dml ON geo.audit_journal
    USING (sentin8_context_initialized() AND env_id = sentin8_current_env_id())
    WITH CHECK (sentin8_context_initialized() AND env_id = sentin8_current_env_id());


-- School point set (the operator seed loads assets/schools.csv).
CREATE TABLE IF NOT EXISTS geo.schools (
    env_id          UUID NOT NULL,
    code            INTEGER NOT NULL,
    name            TEXT NOT NULL,
    level           TEXT NOT NULL DEFAULT '',
    language        TEXT NOT NULL DEFAULT '',
    grade           TEXT NOT NULL DEFAULT '',
    type            TEXT NOT NULL DEFAULT '',
    rating          TEXT NOT NULL DEFAULT '',
    latitude        DOUBLE PRECISION NOT NULL,
    longitude       DOUBLE PRECISION NOT NULL,
    created_at      TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (env_id, code)
);
CREATE INDEX IF NOT EXISTS idx_geo_schools_location
    ON geo.schools (env_id, latitude, longitude);
ALTER TABLE geo.schools ENABLE ROW LEVEL SECURITY;
ALTER TABLE geo.schools FORCE ROW LEVEL SECURITY;
DROP POLICY IF EXISTS geo_schools_tenant ON geo.schools;
CREATE POLICY geo_schools_tenant ON geo.schools
    USING (sentin8_context_initialized() AND env_id = sentin8_current_env_id())
    WITH CHECK (sentin8_context_initialized() AND env_id = sentin8_current_env_id());

-- Mall point set (the operator seed loads assets/malls_ontario.csv).
CREATE TABLE IF NOT EXISTS geo.malls (
    env_id          UUID NOT NULL,
    name            TEXT NOT NULL,
    address         TEXT NOT NULL DEFAULT '',
    stores          INTEGER NOT NULL DEFAULT 0,
    latitude        DOUBLE PRECISION NOT NULL,
    longitude       DOUBLE PRECISION NOT NULL,
    created_at      TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (env_id, name)
);
CREATE INDEX IF NOT EXISTS idx_geo_malls_location
    ON geo.malls (env_id, latitude, longitude);
ALTER TABLE geo.malls ENABLE ROW LEVEL SECURITY;
ALTER TABLE geo.malls FORCE ROW LEVEL SECURITY;
DROP POLICY IF EXISTS geo_malls_tenant ON geo.malls;
CREATE POLICY geo_malls_tenant ON geo.malls
    USING (sentin8_context_initialized() AND env_id = sentin8_current_env_id())
    WITH CHECK (sentin8_context_initialized() AND env_id = sentin8_current_env_id());

-- Building tile cache (the tile proxy stores the fetched payload by key).
CREATE TABLE IF NOT EXISTS geo.building_tiles (
    env_id          UUID NOT NULL,
    zoom            INTEGER NOT NULL,
    tile_x          INTEGER NOT NULL,
    tile_y          INTEGER NOT NULL,
    payload         JSONB NOT NULL,
    created_at      TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (env_id, zoom, tile_x, tile_y)
);
ALTER TABLE geo.building_tiles ENABLE ROW LEVEL SECURITY;
ALTER TABLE geo.building_tiles FORCE ROW LEVEL SECURITY;
DROP POLICY IF EXISTS geo_building_tiles_tenant ON geo.building_tiles;
CREATE POLICY geo_building_tiles_tenant ON geo.building_tiles
    USING (sentin8_context_initialized() AND env_id = sentin8_current_env_id())
    WITH CHECK (sentin8_context_initialized() AND env_id = sentin8_current_env_id());

DO $$
BEGIN
    IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'real8_geo_service') THEN
        ALTER ROLE real8_geo_service SET search_path = geo, public;
        GRANT USAGE ON SCHEMA geo TO real8_geo_service;
        GRANT SELECT, INSERT, UPDATE, DELETE ON ALL TABLES IN SCHEMA geo TO real8_geo_service;
        GRANT USAGE, SELECT ON ALL SEQUENCES IN SCHEMA geo TO real8_geo_service;
    END IF;
END $$;
