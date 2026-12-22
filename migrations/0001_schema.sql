-- Your Spotify schema.
--
-- Ids that come from Spotify use the "C" collation: they are opaque, and rankings break ties on
-- them byte by byte, as MongoDB did.
--
-- Plays, tracks and albums may name a track, album or artist that is not stored yet, for example
-- when Spotify failed to return it. Those columns have no foreign key on purpose. Queries skip the
-- missing row, and the repair job fetches it later.

CREATE TABLE users (
    id                     uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    username               text NOT NULL,
    admin                  boolean NOT NULL DEFAULT false,
    spotify_id             text NOT NULL UNIQUE,

    access_token           text,
    refresh_token          text,
    token_expires_at       timestamptz NOT NULL DEFAULT 'epoch',
    -- Start of the next poll of recently played tracks.
    last_polled_at         timestamptz NOT NULL DEFAULT now() - interval '1 day',
    -- Lets anyone with the link read this user's statistics.
    public_token           text UNIQUE,
    first_listened_at      timestamptz,

    history_line           boolean NOT NULL DEFAULT false,
    preferred_stats_period text NOT NULL DEFAULT 'month'
        CHECK (preferred_stats_period IN ('day', 'week', 'month', 'year')),
    nb_elements            integer NOT NULL DEFAULT 10 CHECK (nb_elements BETWEEN 5 AND 50),
    metric_used            text NOT NULL DEFAULT 'number'
        CHECK (metric_used IN ('number', 'duration')),
    dark_mode              text NOT NULL DEFAULT 'follow'
        CHECK (dark_mode IN ('follow', 'dark', 'light')),
    -- NULL means the server's time zone.
    timezone               text,
    date_format            text NOT NULL DEFAULT 'default',

    created_at             timestamptz NOT NULL DEFAULT now(),
    -- Set by the first MongoDB import. Later imports leave the user's settings alone.
    mongo_imported_at      timestamptz
);

CREATE TABLE user_blacklisted_artists (
    user_id    uuid NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    artist_id  text COLLATE "C" NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (user_id, artist_id)
);

CREATE TABLE artists (
    id            text COLLATE "C" PRIMARY KEY,
    name          text NOT NULL,
    genres        text[] NOT NULL DEFAULT '{}',
    images        jsonb NOT NULL DEFAULT '[]',
    external_urls jsonb NOT NULL DEFAULT '{}',
    href          text NOT NULL DEFAULT '',
    uri           text NOT NULL DEFAULT ''
);

CREATE TABLE albums (
    id                     text COLLATE "C" PRIMARY KEY,
    name                   text NOT NULL,
    album_type             text NOT NULL DEFAULT '',
    genres                 text[] NOT NULL DEFAULT '{}',
    images                 jsonb NOT NULL DEFAULT '[]',
    copyrights             jsonb NOT NULL DEFAULT '[]',
    external_urls          jsonb NOT NULL DEFAULT '{}',
    href                   text NOT NULL DEFAULT '',
    uri                    text NOT NULL DEFAULT '',
    -- "1999", "1999-12" or "1999-12-31", depending on the precision.
    release_date           text NOT NULL DEFAULT '',
    release_date_precision text NOT NULL DEFAULT ''
);

CREATE TABLE tracks (
    id            text COLLATE "C" PRIMARY KEY,
    name          text NOT NULL,
    album_id      text COLLATE "C" NOT NULL,
    disc_number   integer NOT NULL DEFAULT 1,
    track_number  integer NOT NULL DEFAULT 1,
    duration_ms   integer NOT NULL DEFAULT 0,
    explicit      boolean NOT NULL DEFAULT false,
    is_local      boolean NOT NULL DEFAULT false,
    preview_url   text,
    external_urls jsonb NOT NULL DEFAULT '{}',
    href          text NOT NULL DEFAULT '',
    uri           text NOT NULL DEFAULT ''
);
CREATE INDEX tracks_album_id_idx ON tracks (album_id);

-- Position 0 is the primary artist.
CREATE TABLE album_artists (
    album_id  text COLLATE "C" NOT NULL REFERENCES albums (id) ON DELETE CASCADE,
    position  integer NOT NULL CHECK (position >= 0),
    artist_id text COLLATE "C" NOT NULL,
    PRIMARY KEY (album_id, position)
);
CREATE INDEX album_artists_artist_id_idx ON album_artists (artist_id);

CREATE TABLE track_artists (
    track_id  text COLLATE "C" NOT NULL REFERENCES tracks (id) ON DELETE CASCADE,
    position  integer NOT NULL CHECK (position >= 0),
    artist_id text COLLATE "C" NOT NULL,
    PRIMARY KEY (track_id, position)
);
CREATE INDEX track_artists_artist_id_idx ON track_artists (artist_id, position);

-- One row per listen. Album, artists and duration are copied from the track so that statistics
-- do not have to join it.
CREATE TABLE plays (
    id                    bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    user_id               uuid NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    track_id              text COLLATE "C" NOT NULL,
    album_id              text COLLATE "C",
    primary_artist_id     text COLLATE "C",
    artist_ids            text[] NOT NULL DEFAULT '{}',
    duration_ms           integer NOT NULL DEFAULT 0,
    played_at             timestamptz NOT NULL,
    -- The primary artist is on the user's blacklist.
    blacklisted_by_artist boolean NOT NULL DEFAULT false,
    CONSTRAINT plays_user_track_time_key UNIQUE (user_id, track_id, played_at)
);
CREATE INDEX plays_user_time_idx ON plays (user_id, played_at);
CREATE INDEX plays_user_artist_idx ON plays (user_id, primary_artist_id);
CREATE INDEX plays_user_album_idx ON plays (user_id, album_id);
CREATE INDEX plays_track_id_idx ON plays (track_id);

CREATE TABLE import_jobs (
    id         uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    user_id    uuid NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    kind       text NOT NULL CHECK (kind IN ('privacy', 'full-privacy', 'mongodb')),
    status     text NOT NULL DEFAULT 'progress'
        CHECK (status IN ('progress', 'success', 'failure', 'failure-removed')),
    total      integer NOT NULL CHECK (total >= 0),
    current    integer NOT NULL DEFAULT 0 CHECK (current >= 0),
    -- Uploaded files, inside IMPORT_DIR. Empty for MongoDB imports.
    file_paths text[] NOT NULL DEFAULT '{}',
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX import_jobs_user_id_idx ON import_jobs (user_id, created_at DESC);
CREATE UNIQUE INDEX import_jobs_one_running_per_user_idx ON import_jobs (user_id)
    WHERE status = 'progress';

-- Single-row tables: the primary key can only be true.
CREATE TABLE global_preferences (
    id                  boolean PRIMARY KEY DEFAULT true CHECK (id),
    allow_registrations boolean NOT NULL DEFAULT true,
    allow_affinity      boolean NOT NULL DEFAULT true
);
INSERT INTO global_preferences DEFAULT VALUES;

CREATE TABLE private_data (
    id              boolean PRIMARY KEY DEFAULT true CHECK (id),
    jwt_private_key text NOT NULL
);
