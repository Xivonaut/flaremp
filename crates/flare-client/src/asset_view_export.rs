//! Read-only, original local accepted-view export for presentation consumers.
use crate::entity_inspector::{Inspector, InspectorError};
use flare_core::EntityId;
use flare_protocol::{encode_snapshot, CodecError};
use flare_sync::{ClientView, Snapshot};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AssetViewExportError {
    InvalidView(InspectorError),
    Codec(CodecError),
}

/// Export the latest accepted whole view, not the last received delta. The
/// existing inspector validates own-player identity, dimensions and coordinates.
/// No input acknowledgement or connection identity is exported by this helper.
pub fn export_full_view(view: &ClientView, own: EntityId) -> Result<Vec<u8>, AssetViewExportError> {
    let inspector = Inspector::new(view, own).map_err(AssetViewExportError::InvalidView)?;
    let entities = view.entities().expect("validated accepted view");
    // ClientView stores an ordered BTreeMap, so this produces canonical ID order.
    let snapshot = Snapshot {
        tick: inspector.tick(),
        baseline: None,
        last_input: 0,
        upserts: entities.values().copied().collect(),
        removes: Vec::new(),
    };
    encode_snapshot(&snapshot).map_err(AssetViewExportError::Codec)
}
