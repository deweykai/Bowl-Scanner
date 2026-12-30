CREATE TABLE users (
    id              INTEGER PRIMARY KEY,
    username        TEXT NOT NULL UNIQUE COLLATE NOCASE,
    display_name    TEXT NOT NULL,
    password_hash   TEXT NOT NULL,
    source_location TEXT NOT NULL DEFAULT '',
    created_at      TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now'))
);

-- Only a hash of the session token is stored, so a leaked database
-- cannot be used to log in.
CREATE TABLE sessions (
    token_hash TEXT PRIMARY KEY,
    user_id    INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    expires_at INTEGER NOT NULL
);

-- AUTOINCREMENT makes the id the shared, never-reused package counter:
-- the reference shown to users is "PKG" plus the zero-padded id.
CREATE TABLE packages (
    id           INTEGER PRIMARY KEY AUTOINCREMENT,
    source       TEXT NOT NULL,
    destination  TEXT NOT NULL DEFAULT '',
    package_date TEXT NOT NULL,
    status       TEXT NOT NULL DEFAULT 'pending' CHECK (status IN ('pending', 'closed')),
    created_by   INTEGER NOT NULL REFERENCES users(id),
    created_at   TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
    closed_at    TEXT
);

-- One row per bowl per package: the same serial may appear in many packages,
-- but only once within a package.
CREATE TABLE bowls (
    id                INTEGER PRIMARY KEY,
    package_id        INTEGER NOT NULL REFERENCES packages(id) ON DELETE CASCADE,
    serial            TEXT NOT NULL DEFAULT '',
    size              TEXT NOT NULL DEFAULT '',
    note              TEXT NOT NULL DEFAULT '',
    previous_location TEXT NOT NULL DEFAULT '',
    material          TEXT NOT NULL DEFAULT '',
    alchemy           TEXT NOT NULL DEFAULT '',
    status            TEXT NOT NULL DEFAULT 'unchecked'
                      CHECK (status IN ('unchecked', 'checking', 'verified', 'failed')),
    status_detail     TEXT NOT NULL DEFAULT '',
    -- Bumped for every label upload, so a slow check of a replaced label is ignored.
    check_id          INTEGER NOT NULL DEFAULT 0,
    -- Set when a person, rather than the automatic check, verified the bowl.
    verified_by       INTEGER REFERENCES users(id)
);
CREATE INDEX bowls_package ON bowls(package_id);
CREATE UNIQUE INDEX bowls_serial_per_package
    ON bowls(package_id, serial COLLATE NOCASE) WHERE serial <> '';

CREATE TABLE photos (
    id           INTEGER PRIMARY KEY AUTOINCREMENT,
    bowl_id      INTEGER NOT NULL REFERENCES bowls(id) ON DELETE CASCADE,
    kind         TEXT NOT NULL CHECK (kind IN ('label', 'extra')),
    filename     TEXT NOT NULL,
    content_type TEXT NOT NULL,
    created_at   TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now'))
);
CREATE INDEX photos_bowl ON photos(bowl_id);
CREATE UNIQUE INDEX one_label_per_bowl ON photos(bowl_id) WHERE kind = 'label';
