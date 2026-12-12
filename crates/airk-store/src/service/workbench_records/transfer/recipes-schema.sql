-- SPDX-License-Identifier: Apache-2.0
-- Logical layout for airk.workbench.import-store/4.
CREATE TABLE wb_import_format (
    singleton INTEGER PRIMARY KEY CHECK (singleton = 1),
    version TEXT NOT NULL
) STRICT;
INSERT INTO wb_import_format (singleton, version)
VALUES (1, 'airk.workbench.import-store/4');

CREATE TABLE wb_import_origin (
    origin_scope TEXT PRIMARY KEY CHECK (
        length(origin_scope) = 64 AND origin_scope NOT GLOB '*[^0-9a-f]*'
    ),
    workspace TEXT NOT NULL,
    index_name TEXT NOT NULL
) STRICT, WITHOUT ROWID;

CREATE TABLE wb_import_root (
    origin_scope TEXT NOT NULL,
    root_scope TEXT NOT NULL CHECK (
        length(root_scope) = 64 AND root_scope NOT GLOB '*[^0-9a-f]*'
    ),
    root_name TEXT NOT NULL,
    PRIMARY KEY (origin_scope, root_scope),
    FOREIGN KEY (origin_scope) REFERENCES wb_import_origin (origin_scope)
) STRICT, WITHOUT ROWID;

CREATE TABLE wb_import_item (
    origin_scope TEXT NOT NULL,
    kind TEXT NOT NULL CHECK (kind IN ('record', 'trail_event')),
    id TEXT NOT NULL CHECK (
        length(id) = 32 AND id NOT GLOB '*[^0-9a-f]*'
        AND id <> '00000000000000000000000000000000'
    ),
    class TEXT NOT NULL CHECK (class IN (
        'conversation', 'brief', 'decision', 'selected_evidence',
        'change_report', 'review_note', 'activity', 'saved_query', 'reusable_read_plan'
    ) AND (kind = 'record' OR class = 'activity')),
    expires_at_ms INTEGER CHECK (expires_at_ms BETWEEN 0 AND 9007199254740991),
    payload_json BLOB NOT NULL CHECK (
        length(payload_json) BETWEEN 1 AND
        CASE kind WHEN 'record' THEN 1048576 ELSE 65536 END
    ),
    payload_sha256 BLOB NOT NULL CHECK (length(payload_sha256) = 32),
    sender_envelope TEXT NOT NULL CHECK (sender_envelope = 'airk.workbench.transfer/3'),
    PRIMARY KEY (origin_scope, kind, id),
    FOREIGN KEY (origin_scope) REFERENCES wb_import_origin (origin_scope)
) STRICT, WITHOUT ROWID;

CREATE TABLE wb_import_removed (
    origin_scope TEXT NOT NULL CHECK (
        length(origin_scope) = 64 AND origin_scope NOT GLOB '*[^0-9a-f]*'
    ),
    kind TEXT NOT NULL CHECK (kind IN ('record', 'trail_event')),
    id TEXT NOT NULL CHECK (
        length(id) = 32 AND id NOT GLOB '*[^0-9a-f]*'
        AND id <> '00000000000000000000000000000000'
    ),
    PRIMARY KEY (origin_scope, kind, id)
) STRICT, WITHOUT ROWID;
