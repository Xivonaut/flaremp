use flare_client::entity_inspector::{Filter, Inspector, InspectorError, MAX_PAGE};
use flare_core::{Entity, EntityId, EntityKind, Vec3, WORLD_LIMIT};
use flare_sync::{ClientView, Snapshot};

fn entity(id: u64, kind: EntityKind, x: f32) -> Entity {
    Entity {
        id: EntityId(id),
        kind,
        dimension: 0,
        position: Vec3::new(x, 0.0, 0.0),
    }
}
fn full(entities: Vec<Entity>) -> ClientView {
    let mut view = ClientView::default();
    assert!(view.apply(&Snapshot {
        tick: 1,
        baseline: None,
        last_input: 0,
        upserts: entities,
        removes: vec![]
    }));
    view
}

#[test]
fn lookup_and_filtered_pages_use_only_the_accepted_view() {
    let view = full(vec![
        entity(1, EntityKind::Player, 0.0),
        entity(4, EntityKind::Object, 20.0),
        entity(3, EntityKind::Object, 4.0),
        entity(2, EntityKind::Vehicle, 2.0),
    ]);
    let inspector = Inspector::new(&view, EntityId(1)).unwrap();
    assert!(inspector.get(EntityId(1)).unwrap().is_self);
    assert_eq!(inspector.get(EntityId(3)).unwrap().distance_squared, 16.0);
    assert!(inspector.get(EntityId(99)).is_none());
    let filter = Filter {
        kind: Some(EntityKind::Object),
        radius: Some(20.0),
        include_self: false,
    };
    let first = inspector.page(filter, 1, None).unwrap();
    assert_eq!(first.rows[0].entity.id, EntityId(3));
    let next = inspector.page(filter, 1, first.next).unwrap();
    assert_eq!(next.rows[0].entity.id, EntityId(4));
    assert!(next.next.is_none());
    let radius = inspector
        .page(
            Filter {
                radius: Some(2.0),
                include_self: true,
                kind: None,
            },
            MAX_PAGE,
            None,
        )
        .unwrap();
    assert_eq!(
        radius
            .rows
            .iter()
            .map(|r| r.entity.id.0)
            .collect::<Vec<_>>(),
        [1, 2]
    );
}

#[test]
fn page_bounds_and_continuation_preserve_deterministic_order() {
    let view = full(
        (1..=512)
            .map(|i| {
                entity(
                    i,
                    if i == 1 {
                        EntityKind::Player
                    } else {
                        EntityKind::Object
                    },
                    0.0,
                )
            })
            .collect(),
    );
    let inspector = Inspector::new(&view, EntityId(1)).unwrap();
    assert_eq!(
        inspector.page(Filter::default(), 0, None),
        Err(InspectorError::InvalidPageSize)
    );
    assert_eq!(
        inspector.page(Filter::default(), MAX_PAGE + 1, None),
        Err(InspectorError::InvalidPageSize)
    );
    let mut cursor = None;
    let mut ids = Vec::new();
    loop {
        let page = inspector.page(Filter::default(), MAX_PAGE, cursor).unwrap();
        assert!(page.rows.len() <= MAX_PAGE);
        ids.extend(page.rows.iter().map(|r| r.entity.id.0));
        cursor = page.next;
        if cursor.is_none() {
            break;
        }
    }
    assert_eq!(ids, (2..=512).collect::<Vec<_>>());
}

#[test]
fn changed_view_and_filter_reject_old_cursor_and_removed_entity_disappears() {
    let mut view = full(vec![
        entity(1, EntityKind::Player, 0.0),
        entity(2, EntityKind::Object, 1.0),
        entity(3, EntityKind::Object, 2.0),
    ]);
    let inspector = Inspector::new(&view, EntityId(1)).unwrap();
    let cursor = inspector.page(Filter::default(), 1, None).unwrap().next;
    assert_eq!(
        inspector.page(
            Filter {
                include_self: true,
                ..Default::default()
            },
            1,
            cursor
        ),
        Err(InspectorError::StaleCursor)
    );
    assert!(view.apply(&Snapshot {
        tick: 2,
        baseline: Some(1),
        last_input: 0,
        upserts: vec![],
        removes: vec![EntityId(2)]
    }));
    let inspector = Inspector::new(&view, EntityId(1)).unwrap();
    assert!(inspector.get(EntityId(2)).is_none());
    assert_eq!(
        inspector.page(Filter::default(), 1, cursor),
        Err(InspectorError::StaleCursor)
    );
}

#[test]
fn missing_and_invalid_views_or_filters_fail_closed() {
    assert!(matches!(
        Inspector::new(&ClientView::default(), EntityId(1)),
        Err(InspectorError::NoView)
    ));
    let mut other = entity(2, EntityKind::Object, 0.0);
    other.dimension = 1;
    for invalid in [
        other,
        entity(2, EntityKind::Object, f32::NAN),
        entity(0, EntityKind::Object, 0.0),
    ] {
        let view = full(vec![entity(1, EntityKind::Player, 0.0), invalid]);
        assert!(matches!(
            Inspector::new(&view, EntityId(1)),
            Err(InspectorError::InvalidView)
        ));
    }
    let view = full(vec![entity(1, EntityKind::Player, 0.0)]);
    assert!(matches!(
        Inspector::new(&view, EntityId(2)),
        Err(InspectorError::InvalidView)
    ));
    let inspector = Inspector::new(&view, EntityId(1)).unwrap();
    for radius in [
        f32::NAN,
        f32::INFINITY,
        f32::NEG_INFINITY,
        -1.0,
        WORLD_LIMIT * 4.0 + 1.0,
    ] {
        assert_eq!(
            inspector.page(
                Filter {
                    radius: Some(radius),
                    ..Default::default()
                },
                1,
                None
            ),
            Err(InspectorError::InvalidFilter)
        );
    }
    for radius in [0.0, WORLD_LIMIT * 4.0] {
        assert!(inspector
            .page(
                Filter {
                    radius: Some(radius),
                    ..Default::default()
                },
                1,
                None,
            )
            .is_ok());
    }
}
