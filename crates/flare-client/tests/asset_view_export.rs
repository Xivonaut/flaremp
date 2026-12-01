use flare_client::asset_view_export::{
    export_full_view, AssetViewBatch, AssetViewBatchError, AssetViewExportError,
    MAX_ASSET_VIEW_BATCH, MAX_ASSET_VIEW_BATCH_BYTES,
};
use flare_client::entity_inspector::InspectorError;
use flare_core::{Entity, EntityId, EntityKind, Vec3};
use flare_protocol::decode_snapshot;
use flare_sync::{ApplyStatus, ClientView, Snapshot, MAX_FULL_FRAME_BYTES, MAX_VISIBLE};

fn entity(id: u64, kind: EntityKind, x: f32) -> Entity {
    Entity {
        id: EntityId(id),
        kind,
        dimension: 7,
        position: Vec3::new(x, 0.0, 0.0),
    }
}

fn full(entities: Vec<Entity>) -> ClientView {
    let mut view = ClientView::default();
    assert!(view.apply(&Snapshot {
        tick: 1,
        baseline: None,
        last_input: 9,
        upserts: entities,
        removes: vec![],
    }));
    view
}

#[test]
fn reconstructed_delta_exports_the_complete_latest_view_without_input_metadata() {
    let own = entity(1, EntityKind::Player, 0.0);
    let removed = entity(2, EntityKind::Object, 2.0);
    let retained = entity(u64::MAX, EntityKind::Vehicle, 4.0);
    let added = entity(3, EntityKind::Npc, 3.0);
    let mut view = full(vec![own, removed, retained]);
    let updated = entity(1, EntityKind::Player, 1.0);
    assert_eq!(
        view.apply_status(&Snapshot {
            tick: 2,
            baseline: Some(1),
            last_input: 10,
            upserts: vec![updated, added],
            removes: vec![removed.id],
        }),
        ApplyStatus::Applied
    );
    let encoded = export_full_view(&view, own.id).unwrap();
    let snapshot = decode_snapshot(&encoded).unwrap();
    assert_eq!(snapshot.tick, 2);
    assert_eq!(snapshot.baseline, None);
    assert_eq!(snapshot.last_input, 0);
    assert!(snapshot.removes.is_empty());
    assert_eq!(snapshot.upserts, vec![updated, added, retained]);
    assert_eq!(
        view.apply_status(&Snapshot {
            tick: 3,
            baseline: Some(0),
            last_input: 11,
            upserts: vec![removed],
            removes: vec![],
        }),
        ApplyStatus::MissingBaseline
    );
    assert_eq!(export_full_view(&view, own.id).unwrap(), encoded);
}

#[test]
fn maximum_full_view_is_bounded_and_canonical() {
    let own = EntityId(1);
    let mut records: Vec<_> = (1..=MAX_VISIBLE as u64)
        .map(|id| {
            entity(
                id,
                if id == own.0 {
                    EntityKind::Player
                } else {
                    EntityKind::Object
                },
                0.0,
            )
        })
        .collect();
    let expected = records.clone();
    records.reverse();
    let view = full(records);
    let bytes = export_full_view(&view, own).unwrap();
    assert_eq!(bytes.len(), MAX_FULL_FRAME_BYTES);
    assert_eq!(decode_snapshot(&bytes).unwrap().upserts, expected);
}

#[test]
fn invalid_accepted_view_cannot_be_exported() {
    let own = entity(1, EntityKind::Player, 0.0);
    let other = entity(2, EntityKind::Object, 0.0);
    assert_eq!(
        export_full_view(&ClientView::default(), own.id),
        Err(AssetViewExportError::InvalidView(InspectorError::NoView))
    );
    let mixed = Entity {
        dimension: 8,
        ..other
    };
    for view in [
        full(vec![other]),
        full(vec![entity(1, EntityKind::Object, 0.0)]),
        full(vec![own, mixed]),
        full(vec![own, entity(2, EntityKind::Object, f32::NAN)]),
        full(vec![own, entity(0, EntityKind::Object, 0.0)]),
    ] {
        assert_eq!(
            export_full_view(&view, own.id),
            Err(AssetViewExportError::InvalidView(
                InspectorError::InvalidView
            ))
        );
    }
}

#[test]
fn finite_capture_rejects_stale_and_invalid_views_without_changing_batch() {
    let own = entity(1, EntityKind::Player, 0.0);
    let remote = entity(2, EntityKind::Object, 2.0);
    let mut view = full(vec![own, remote]);
    let mut batch = AssetViewBatch::new(own.id);
    assert_eq!(
        batch.capture(&ClientView::default()),
        Err(AssetViewBatchError::Export(
            AssetViewExportError::InvalidView(InspectorError::NoView)
        ))
    );
    batch.capture(&view).unwrap();
    let first = batch.as_bytes().to_vec();
    assert_eq!(batch.capture(&view), Err(AssetViewBatchError::Stale));
    let mixed = Entity {
        dimension: 8,
        ..remote
    };
    let mut invalid = full(vec![own, remote]);
    assert!(invalid.apply(&Snapshot {
        tick: 2,
        baseline: Some(1),
        last_input: 0,
        upserts: vec![mixed],
        removes: vec![],
    }));
    assert_eq!(
        batch.capture(&invalid),
        Err(AssetViewBatchError::Export(
            AssetViewExportError::InvalidView(InspectorError::InvalidView)
        ))
    );
    assert_eq!(batch.count(), 1);
    assert_eq!(batch.as_bytes(), first.as_slice());
    assert!(view.apply(&Snapshot {
        tick: 2,
        baseline: Some(1),
        last_input: 0,
        upserts: vec![entity(2, EntityKind::Object, 3.0)],
        removes: vec![],
    }));
    batch.capture(&view).unwrap();
    assert_eq!(batch.count(), 2);
    assert_eq!(&batch.as_bytes()[..first.len()], first.as_slice());
}

#[test]
fn finite_capture_enforces_exact_four_maximum_record_budget() {
    let own = EntityId(1);
    let records: Vec<_> = (1..=MAX_VISIBLE as u64)
        .map(|id| {
            entity(
                id,
                if id == own.0 {
                    EntityKind::Player
                } else {
                    EntityKind::Object
                },
                0.0,
            )
        })
        .collect();
    let mut batch = AssetViewBatch::new(own);
    let mut view = ClientView::default();
    for tick in 1..=MAX_ASSET_VIEW_BATCH as u64 + 1 {
        assert!(view.apply(&Snapshot {
            tick,
            baseline: None,
            last_input: 0,
            upserts: records.clone(),
            removes: vec![],
        }));
        if tick <= MAX_ASSET_VIEW_BATCH as u64 {
            batch.capture(&view).unwrap();
        } else {
            let before = batch.as_bytes().to_vec();
            assert_eq!(batch.capture(&view), Err(AssetViewBatchError::Capacity));
            assert_eq!(batch.as_bytes(), before.as_slice());
        }
    }
    assert_eq!(batch.count(), MAX_ASSET_VIEW_BATCH);
    assert_eq!(batch.as_bytes().len(), MAX_ASSET_VIEW_BATCH_BYTES);
}
