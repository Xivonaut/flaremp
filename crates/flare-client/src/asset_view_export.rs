//! Read-only, original local accepted-view export for presentation consumers.
use crate::entity_inspector::{Inspector, InspectorError};
use flare_core::EntityId;
use flare_protocol::{
    encode_snapshot,
    record::{encode_record, RecordError, RecordKind},
    CodecError,
};
use flare_sync::{ClientView, Snapshot, MAX_FULL_FRAME_BYTES};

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

pub const MAX_ASSET_VIEW_BATCH: usize = 4;
pub const MAX_ASSET_VIEW_BATCH_BYTES: usize = MAX_ASSET_VIEW_BATCH * (4 + MAX_FULL_FRAME_BYTES);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AssetViewBatchError {
    Capacity,
    Stale,
    Export(AssetViewExportError),
    Record(RecordError),
}

/// Finite local fixture capture: four accepted full-view records at most.
/// Capture performs no I/O, and the caller owns the eventual output.
pub struct AssetViewBatch {
    own: EntityId,
    last_tick: Option<u64>,
    count: usize,
    bytes: Vec<u8>,
}

impl AssetViewBatch {
    pub fn new(own: EntityId) -> Self {
        Self {
            own,
            last_tick: None,
            count: 0,
            bytes: Vec::with_capacity(MAX_ASSET_VIEW_BATCH_BYTES),
        }
    }

    pub fn capture(&mut self, view: &ClientView) -> Result<(), AssetViewBatchError> {
        if self.count == MAX_ASSET_VIEW_BATCH {
            return Err(AssetViewBatchError::Capacity);
        }
        let Some(tick) = view.latest_tick() else {
            return Err(AssetViewBatchError::Export(
                AssetViewExportError::InvalidView(InspectorError::NoView),
            ));
        };
        if self.last_tick.is_some_and(|last| tick <= last) {
            return Err(AssetViewBatchError::Stale);
        }
        let frame = export_full_view(view, self.own).map_err(AssetViewBatchError::Export)?;
        let record =
            encode_record(RecordKind::Server, &frame).map_err(AssetViewBatchError::Record)?;
        if record.len() > MAX_ASSET_VIEW_BATCH_BYTES - self.bytes.len() {
            return Err(AssetViewBatchError::Capacity);
        }
        self.bytes.extend_from_slice(&record);
        self.last_tick = Some(tick);
        self.count += 1;
        Ok(())
    }

    pub fn count(&self) -> usize {
        self.count
    }

    pub fn as_bytes(&self) -> &[u8] {
        &self.bytes
    }
}
