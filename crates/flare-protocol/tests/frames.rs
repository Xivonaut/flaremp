use flare_core::{Entity, EntityId, EntityKind, Input, OwnedInput, OwnershipGeneration, Vec3};
use flare_protocol::{
    decode_client, decode_lease_view, decode_owned_input, decode_snapshot, encode_client,
    encode_lease_view, encode_owned_input, encode_snapshot, ClientMessage, CodecError, LeaseView,
    LeaseViewEntry, MAX_FRAME_BYTES, MAX_LEASE_VIEW_FRAME_BYTES, OWNED_INPUT_FRAME_BYTES,
};

#[test]
fn committed_pose_codec_and_exact_pair_are_bounded() {
    use flare_protocol::{
        decode_lease_pose_view, encode_lease_pose_view, validate_lease_pose_pair, LeasePoseEntry,
        LeasePoseView, MAX_LEASE_POSE_FRAME_BYTES,
    };
    let mut poses = LeasePoseView {
        tick: 2,
        entries: (1..=flare_sync::MAX_VISIBLE as u64)
            .map(|id| LeasePoseEntry {
                entity: EntityId(id),
                dimension: 0,
                position: Vec3::default(),
            })
            .collect(),
    };
    let leases = LeaseView {
        tick: 2,
        entries: poses
            .entries
            .iter()
            .map(|p| LeaseViewEntry {
                entity: p.entity,
                generation: OwnershipGeneration(1),
                expires_at_tick: 10,
                last_applied_input: 1,
            })
            .collect(),
    };
    let bytes = encode_lease_pose_view(&poses).unwrap();
    assert_eq!(bytes.len(), MAX_LEASE_POSE_FRAME_BYTES);
    assert_eq!(decode_lease_pose_view(&bytes), Ok(poses.clone()));
    assert_eq!(validate_lease_pose_pair(&leases, &poses), Ok(()));
    assert_eq!(
        decode_lease_pose_view(&bytes[..bytes.len() - 1]),
        Err(CodecError::Length)
    );
    poses.tick += 1;
    assert!(validate_lease_pose_pair(&leases, &poses).is_err());
    poses.tick -= 1;
    poses.entries[0].position.x = f32::NAN;
    assert_eq!(
        encode_lease_pose_view(&poses),
        Err(CodecError::InvalidValue)
    );
    poses.entries.clear();
    assert_eq!(
        decode_lease_pose_view(&encode_lease_pose_view(&poses).unwrap()),
        Ok(poses.clone())
    );
    assert!(validate_lease_pose_pair(&leases, &poses).is_err());
}
use flare_sync::{ApplyStatus, ClientView, Snapshot, MAX_VISIBLE};

fn entity(id: u64) -> Entity {
    Entity {
        id: EntityId(id),
        kind: EntityKind::Object,
        dimension: 3,
        position: Vec3::new(1.0, -2.0, 3.0),
    }
}

#[test]
fn lease_view_codec_is_bounded_canonical_and_separate_from_snapshots() {
    let empty = LeaseView {
        tick: 9,
        entries: vec![],
    };
    let bytes = encode_lease_view(&empty).unwrap();
    assert_eq!(&bytes[..8], b"FLMP\x01\x00\x06\x00");
    assert_eq!(bytes.len(), 18);
    assert_eq!(decode_lease_view(&bytes), Ok(empty));
    assert_eq!(decode_snapshot(&bytes), Err(CodecError::Direction));
    let full = LeaseView {
        tick: 9,
        entries: (1..=MAX_VISIBLE as u64)
            .map(|id| LeaseViewEntry {
                entity: EntityId(id),
                generation: OwnershipGeneration(id),
                expires_at_tick: 10,
                last_applied_input: 0,
            })
            .collect(),
    };
    let bytes = encode_lease_view(&full).unwrap();
    assert_eq!(bytes.len(), MAX_LEASE_VIEW_FRAME_BYTES);
    assert_eq!(decode_lease_view(&bytes), Ok(full.clone()));
    for len in [0, 7, 17, 18, bytes.len() - 1] {
        assert_eq!(decode_lease_view(&bytes[..len]), Err(CodecError::Length));
    }
    let mut excessive = bytes.clone();
    excessive[16..18].copy_from_slice(&((MAX_VISIBLE + 1) as u16).to_le_bytes());
    assert_eq!(decode_lease_view(&excessive), Err(CodecError::Count));
    let mut unordered = full.clone();
    unordered.entries.swap(0, 1);
    assert_eq!(encode_lease_view(&unordered), Err(CodecError::EntityOrder));
    for bad in [
        LeaseViewEntry {
            generation: OwnershipGeneration(0),
            ..full.entries[0]
        },
        LeaseViewEntry {
            entity: EntityId(0),
            ..full.entries[0]
        },
        LeaseViewEntry {
            expires_at_tick: 9,
            ..full.entries[0]
        },
        LeaseViewEntry {
            expires_at_tick: 310,
            ..full.entries[0]
        },
    ] {
        assert_eq!(
            encode_lease_view(&LeaseView {
                tick: 9,
                entries: vec![bad]
            }),
            Err(CodecError::InvalidValue)
        );
    }
    let mut invalid = bytes.clone();
    invalid[34..42].copy_from_slice(&9u64.to_le_bytes());
    assert_eq!(decode_lease_view(&invalid), Err(CodecError::InvalidValue));
}

#[test]
fn input_ack_and_resync_round_trip_with_stable_header() {
    let input = ClientMessage::Input(Input {
        sequence: 42,
        x: 0.5,
        y: -1.0,
    });
    let encoded = encode_client(input).unwrap();
    assert_eq!(&encoded[..8], b"FLMP\x01\x00\x01\x00");
    assert_eq!(encoded.len(), 24);
    assert_eq!(decode_client(&encoded), Ok(input));
    for message in [
        ClientMessage::Acknowledge(0),
        ClientMessage::Acknowledge(12),
        ClientMessage::Resync,
    ] {
        assert_eq!(decode_client(&encode_client(message).unwrap()), Ok(message));
    }
}

#[test]
fn optional_owned_input_has_exact_fixed_encoding_and_preserves_legacy_codec() {
    let command = OwnedInput {
        entity: EntityId(0x0102_0304_0506_0708),
        generation: OwnershipGeneration(u64::MAX),
        input: Input {
            sequence: 42,
            x: 0.5,
            y: -1.0,
        },
    };
    let bytes = encode_owned_input(command).unwrap();
    assert_eq!(bytes.len(), OWNED_INPUT_FRAME_BYTES);
    assert_eq!(&bytes[..8], b"FLMP\x01\x00\x05\x00");
    assert_eq!(&bytes[8..16], &command.entity.0.to_le_bytes());
    assert_eq!(&bytes[16..24], &command.generation.0.to_le_bytes());
    assert_eq!(&bytes[24..32], &42u64.to_le_bytes());
    assert_eq!(decode_owned_input(&bytes), Ok(command));
    assert_eq!(decode_client(&bytes), Err(CodecError::Direction));
    assert_eq!(
        decode_owned_input(&encode_client(ClientMessage::Input(command.input)).unwrap()),
        Err(CodecError::Direction)
    );
    for len in 0..bytes.len() {
        assert_eq!(decode_owned_input(&bytes[..len]), Err(CodecError::Length));
    }
    let mut extra = bytes.clone();
    extra.push(0);
    assert_eq!(decode_owned_input(&extra), Err(CodecError::Length));
}

#[test]
fn owned_input_rejects_invalid_structural_values_on_both_codec_directions() {
    let valid = OwnedInput {
        entity: EntityId(1),
        generation: OwnershipGeneration(1),
        input: Input {
            sequence: 1,
            x: 1.0,
            y: 0.0,
        },
    };
    let bytes = encode_owned_input(valid).unwrap();
    for (offset, invalid) in [(8, 0u64), (16, 0), (24, 0)] {
        let mut malformed = bytes.clone();
        malformed[offset..offset + 8].copy_from_slice(&invalid.to_le_bytes());
        assert_eq!(
            decode_owned_input(&malformed),
            Err(CodecError::InvalidValue)
        );
    }
    for malformed in [
        OwnedInput {
            entity: EntityId(0),
            ..valid
        },
        OwnedInput {
            generation: OwnershipGeneration(0),
            ..valid
        },
        OwnedInput {
            input: Input {
                sequence: 0,
                ..valid.input
            },
            ..valid
        },
        OwnedInput {
            input: Input {
                x: f32::NAN,
                ..valid.input
            },
            ..valid
        },
        OwnedInput {
            input: Input {
                y: 2.0,
                ..valid.input
            },
            ..valid
        },
    ] {
        assert_eq!(encode_owned_input(malformed), Err(CodecError::InvalidValue));
    }
    for value in [f32::NAN, f32::INFINITY, 2.0] {
        let mut malformed = bytes.clone();
        malformed[32..36].copy_from_slice(&value.to_le_bytes());
        assert_eq!(
            decode_owned_input(&malformed),
            Err(CodecError::InvalidValue)
        );
    }
}

#[test]
fn full_and_delta_replication_round_trip() {
    let full = Snapshot {
        tick: 0,
        baseline: None,
        last_input: 0,
        upserts: vec![entity(1), entity(2)],
        removes: vec![],
    };
    let delta = Snapshot {
        tick: 2,
        baseline: Some(0),
        last_input: 1,
        upserts: vec![entity(2)],
        removes: vec![EntityId(1)],
    };
    for snapshot in [full, delta] {
        let bytes = encode_snapshot(&snapshot).unwrap();
        assert_eq!(decode_snapshot(&bytes), Ok(snapshot));
        assert_eq!(decode_client(&bytes), Err(CodecError::Direction));
    }
}

#[test]
fn full_view_interchange_matches_shared_original_golden_bytes() {
    let hex = include_str!("../../../sdk/fixture/testdata/entity-view-v1.hex").trim();
    let expected: Vec<u8> = (0..hex.len())
        .step_by(2)
        .map(|offset| u8::from_str_radix(&hex[offset..offset + 2], 16).unwrap())
        .collect();
    let snapshot = Snapshot {
        tick: 0x0102_0304_0506_0708,
        baseline: None,
        last_input: 9,
        upserts: vec![
            Entity {
                id: EntityId(1),
                kind: EntityKind::Player,
                dimension: 7,
                position: Vec3::new(1.0, -2.0, 0.0),
            },
            Entity {
                id: EntityId(u64::MAX),
                kind: EntityKind::Vehicle,
                dimension: 7,
                position: Vec3::new(10.0, 0.0, 0.0),
            },
        ],
        removes: vec![],
    };
    assert_eq!(encode_snapshot(&snapshot).unwrap(), expected);
    assert_eq!(decode_snapshot(&expected), Ok(snapshot));
}

#[test]
fn maximum_full_delta_frame_is_bounded() {
    let snapshot = Snapshot {
        tick: 10,
        baseline: Some(9),
        last_input: 9,
        upserts: (1..=MAX_VISIBLE as u64).map(entity).collect(),
        removes: (MAX_VISIBLE as u64 + 1..=2 * MAX_VISIBLE as u64)
            .map(EntityId)
            .collect(),
    };
    let bytes = encode_snapshot(&snapshot).unwrap();
    assert_eq!(bytes.len(), MAX_FRAME_BYTES);
    assert_eq!(bytes.len(), snapshot.encoded_bytes());
    assert_eq!(decode_snapshot(&bytes), Ok(snapshot));
}

#[test]
fn frame_validation_rejects_version_length_and_invalid_numeric_values() {
    let bytes = encode_client(ClientMessage::Resync).unwrap();
    for size in 0..bytes.len() {
        assert_eq!(decode_client(&bytes[..size]), Err(CodecError::Length));
    }
    let mut wrong_version = bytes.clone();
    wrong_version[4] = 2;
    assert_eq!(decode_client(&wrong_version), Err(CodecError::Version));
    let mut trailing = bytes;
    trailing.push(0);
    assert_eq!(decode_client(&trailing), Err(CodecError::Length));
    assert_eq!(
        decode_snapshot(&vec![0; MAX_FRAME_BYTES + 1]),
        Err(CodecError::Length)
    );
    assert_eq!(
        encode_client(ClientMessage::Input(Input {
            sequence: 0,
            x: 0.0,
            y: 0.0
        })),
        Err(CodecError::InvalidValue)
    );
    assert_eq!(
        encode_client(ClientMessage::Input(Input {
            sequence: 1,
            x: f32::NAN,
            y: 0.0
        })),
        Err(CodecError::InvalidValue)
    );
}

#[test]
fn snapshot_validation_rejects_noncanonical_state() {
    let mut snapshot = Snapshot {
        tick: 2,
        baseline: Some(1),
        last_input: 0,
        upserts: vec![entity(1), entity(1)],
        removes: vec![],
    };
    assert_eq!(encode_snapshot(&snapshot), Err(CodecError::EntityOrder));
    snapshot.upserts.pop();
    snapshot.removes.push(EntityId(1));
    assert_eq!(encode_snapshot(&snapshot), Err(CodecError::EntityOrder));
    snapshot.baseline = None;
    assert_eq!(encode_snapshot(&snapshot), Err(CodecError::Baseline));
    snapshot.removes.clear();
    snapshot.upserts = (1..=MAX_VISIBLE as u64 + 1).map(entity).collect();
    assert_eq!(encode_snapshot(&snapshot), Err(CodecError::Count));
}

#[test]
fn receive_view_enforces_total_entity_capacity_across_deltas() {
    let full = Snapshot {
        tick: 1,
        baseline: None,
        last_input: 0,
        upserts: (1..=MAX_VISIBLE as u64).map(entity).collect(),
        removes: vec![],
    };
    let mut view = ClientView::default();
    let full = decode_snapshot(&encode_snapshot(&full).unwrap()).unwrap();
    assert_eq!(view.apply_status(&full), ApplyStatus::Applied);
    let additional = Snapshot {
        tick: 2,
        baseline: Some(1),
        last_input: 0,
        upserts: vec![entity(MAX_VISIBLE as u64 + 1)],
        removes: vec![],
    };
    let additional = decode_snapshot(&encode_snapshot(&additional).unwrap()).unwrap();
    assert_eq!(view.apply_status(&additional), ApplyStatus::InvalidSnapshot);
    assert_eq!(view.entities().unwrap().len(), MAX_VISIBLE);
}
