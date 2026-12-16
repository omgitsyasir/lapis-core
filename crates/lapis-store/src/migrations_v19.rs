//! Schema version 19: a save's node in the content-addressed history and the blob holding its
//! manifest (`protocol/v1/lapis-sync.md` §3.6, §4). Both stay NULL on rows that are not this
//! device's own local saves.

pub(crate) const V19: &str = "
ALTER TABLE save_lineage ADD COLUMN node_id TEXT;
ALTER TABLE save_lineage ADD COLUMN manifest TEXT;
CREATE INDEX save_lineage_node ON save_lineage(game_id, node_id);
";
