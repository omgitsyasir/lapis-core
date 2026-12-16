//! Schema version 18: the op log and the hybrid logical clock (`protocol/v1/lapis-sync.md`
//! §2). No foreign key points from `sync_ops` to a game: ops outlive the records they edit.

pub(crate) const V18: &str = "
CREATE TABLE sync_ops (
    seq         INTEGER PRIMARY KEY AUTOINCREMENT,
    op_id       TEXT NOT NULL UNIQUE,
    hlc         TEXT NOT NULL,
    device_id   TEXT NOT NULL,
    kind        TEXT NOT NULL,
    entity      TEXT NOT NULL,
    field       TEXT NOT NULL,
    schema      INTEGER NOT NULL,
    op          TEXT NOT NULL,
    from_remote INTEGER NOT NULL,
    applied     INTEGER NOT NULL
);
CREATE INDEX sync_ops_target ON sync_ops(kind, entity, field, hlc);
CREATE INDEX sync_ops_device ON sync_ops(device_id, hlc);

CREATE TABLE sync_clock (
    id         INTEGER PRIMARY KEY CHECK (id = 1),
    wall       INTEGER NOT NULL,
    counter    INTEGER NOT NULL,
    device_id  TEXT,
    backfilled INTEGER NOT NULL
);
INSERT INTO sync_clock VALUES (1, 0, 0, NULL, 0);
";
