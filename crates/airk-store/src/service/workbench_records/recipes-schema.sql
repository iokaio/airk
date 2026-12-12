-- SPDX-License-Identifier: Apache-2.0
-- Logical layout for airk.workbench.store/2.
CREATE TABLE wb_format (
    singleton INTEGER PRIMARY KEY CHECK (singleton = 1),
    version TEXT NOT NULL
) STRICT;
INSERT INTO wb_format (singleton, version) VALUES (1, 'airk.workbench.store/2');

CREATE TABLE wb_class_policy (
    class TEXT PRIMARY KEY CHECK (class IN (
        'conversation', 'brief', 'decision', 'selected_evidence',
        'change_report', 'review_note', 'activity', 'saved_query', 'reusable_read_plan'
    )),
    enabled INTEGER NOT NULL CHECK (enabled IN (0, 1)),
    retention_mode TEXT NOT NULL CHECK (retention_mode IN ('days_90', 'until_removed')),
    capture TEXT CHECK (capture IN ('outline', 'full_text')),
    CHECK ((class IN ('activity', 'conversation', 'saved_query', 'reusable_read_plan')) = (capture IS NOT NULL))
) STRICT, WITHOUT ROWID;

CREATE TABLE wb_sequence_head (
    index_id TEXT NOT NULL,
    session_id TEXT NOT NULL,
    last_sequence INTEGER NOT NULL CHECK (last_sequence BETWEEN 1 AND 9007199254740991),
    PRIMARY KEY (index_id, session_id)
) STRICT, WITHOUT ROWID;

CREATE TABLE wb_record (
    index_id TEXT NOT NULL,
    id TEXT NOT NULL,
    class TEXT NOT NULL CHECK (class IN (
        'conversation', 'brief', 'decision', 'selected_evidence',
        'change_report', 'review_note', 'activity', 'saved_query', 'reusable_read_plan'
    )),
    payload_json BLOB NOT NULL CHECK (length(payload_json) BETWEEN 1 AND 1048576),
    payload_sha256 BLOB NOT NULL CHECK (length(payload_sha256) = 32),
    PRIMARY KEY (index_id, id)
) STRICT, WITHOUT ROWID;

CREATE TABLE wb_recipe_removed (
    index_id TEXT NOT NULL,
    id TEXT NOT NULL,
    PRIMARY KEY (index_id, id)
) STRICT, WITHOUT ROWID;

CREATE TABLE wb_trail_event (
    index_id TEXT NOT NULL,
    id TEXT NOT NULL,
    session_id TEXT NOT NULL,
    sequence INTEGER NOT NULL CHECK (sequence BETWEEN 1 AND 9007199254740991),
    payload_json BLOB NOT NULL CHECK (length(payload_json) BETWEEN 1 AND 65536),
    payload_sha256 BLOB NOT NULL CHECK (length(payload_sha256) = 32),
    PRIMARY KEY (index_id, id),
    UNIQUE (index_id, session_id, sequence),
    FOREIGN KEY (index_id, session_id) REFERENCES wb_sequence_head (index_id, session_id)
) STRICT, WITHOUT ROWID;
