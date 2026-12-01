use flare_core::{EntityId, Input, OwnedInput, OwnershipGeneration};
use flare_protocol::{
    decode_client, decode_owned_input, encode_client, encode_owned_input,
    negotiation::{
        decode_accept, decode_offer, encode_accept, encode_offer, negotiate, Accepted,
        NegotiationError, Offer, CAP_LEASE_VIEW, CAP_OWNED_INPUT, CAP_RESYNC, CORE_CAPABILITIES,
    },
    record::{
        encode_record, read_fixture_record, FixtureReadError, RecordDecoder, RecordError,
        RecordKind,
    },
    ClientMessage, MAX_FRAME_BYTES, OWNED_INPUT_FRAME_BYTES,
};

#[test]
fn pose_capability_requires_lease_view_and_record_is_fragmentable() {
    use flare_protocol::{
        decode_lease_pose_view, encode_lease_pose_view, negotiation::CAP_LEASE_POSE, LeasePoseView,
    };
    let optional = Offer {
        optional: CAP_LEASE_POSE,
        ..Offer::default()
    };
    assert_eq!(negotiate(optional).unwrap().capabilities, CORE_CAPABILITIES);
    let required = Offer {
        required: CORE_CAPABILITIES | CAP_LEASE_POSE,
        ..Offer::default()
    };
    assert!(negotiate(required).is_err());
    let both = Offer {
        optional: CAP_LEASE_VIEW | CAP_LEASE_POSE,
        ..Offer::default()
    };
    let accepted = negotiate(both).unwrap();
    assert_eq!(
        decode_accept(both, &encode_accept(accepted).unwrap()),
        Ok(accepted)
    );
    assert!(encode_accept(Accepted {
        capabilities: CORE_CAPABILITIES | CAP_LEASE_POSE,
        ..accepted
    })
    .is_err());
    let pose = LeasePoseView {
        tick: 3,
        entries: vec![],
    };
    let record = encode_record(
        RecordKind::LeasePoseView,
        &encode_lease_pose_view(&pose).unwrap(),
    )
    .unwrap();
    for split in 0..record.len() {
        let mut decoder = RecordDecoder::new(RecordKind::LeasePoseView);
        assert!(decoder.push(&record[..split]).unwrap().payload.is_none());
        assert_eq!(
            decode_lease_pose_view(&decoder.push(&record[split..]).unwrap().payload.unwrap()),
            Ok(pose.clone())
        );
    }
    assert_eq!(
        RecordDecoder::new(RecordKind::LeasePoseView).push(&19u32.to_le_bytes()),
        Err(RecordError::Length)
    );
}

#[test]
fn lease_view_capability_and_record_length_are_explicit() {
    use flare_protocol::{decode_lease_view, encode_lease_view, LeaseView};
    let offer = Offer {
        optional: CAP_LEASE_VIEW,
        ..Offer::default()
    };
    let accepted = negotiate(offer).unwrap();
    assert_eq!(accepted.capabilities, CORE_CAPABILITIES | CAP_LEASE_VIEW);
    assert_eq!(
        decode_accept(offer, &encode_accept(accepted).unwrap()),
        Ok(accepted)
    );
    let core = negotiate(Offer::default()).unwrap();
    assert_eq!(
        decode_accept(offer, &encode_accept(core).unwrap()),
        Ok(core)
    );
    let required = Offer {
        required: CORE_CAPABILITIES | CAP_LEASE_VIEW,
        ..Offer::default()
    };
    assert_eq!(
        decode_accept(required, &encode_accept(core).unwrap()),
        Err(NegotiationError::InvalidAccept)
    );
    let view = LeaseView {
        tick: 2,
        entries: vec![],
    };
    let payload = encode_lease_view(&view).unwrap();
    assert_eq!(
        encode_record(RecordKind::Server, &payload),
        Err(RecordError::Length)
    );
    let record = encode_record(RecordKind::LeaseView, &payload).unwrap();
    for split in 0..record.len() {
        let mut decoder = RecordDecoder::new(RecordKind::LeaseView);
        assert!(decoder.push(&record[..split]).unwrap().payload.is_none());
        let progress = decoder.push(&record[split..]).unwrap();
        assert_eq!(
            decode_lease_view(&progress.payload.unwrap()),
            Ok(view.clone())
        );
    }
    for invalid in [17u32, 19, 49, 16_434] {
        assert_eq!(
            RecordDecoder::new(RecordKind::LeaseView).push(&invalid.to_le_bytes()),
            Err(RecordError::Length)
        );
    }
}

#[test]
fn blocking_fixture_records_are_bounded_exact_and_do_not_read_ahead() {
    use std::io::{Cursor, Read};
    struct OneByte<R>(R);
    impl<R: Read> Read for OneByte<R> {
        fn read(&mut self, bytes: &mut [u8]) -> std::io::Result<usize> {
            let n = bytes.len().min(1);
            self.0.read(&mut bytes[..n])
        }
    }
    let first = encode_record(
        RecordKind::Client,
        &encode_client(ClientMessage::Acknowledge(1)).unwrap(),
    )
    .unwrap();
    let second = encode_record(
        RecordKind::Client,
        &encode_client(ClientMessage::Resync).unwrap(),
    )
    .unwrap();
    let joined = [first.as_slice(), second.as_slice()].concat();
    let mut reader = OneByte(Cursor::new(joined));
    assert_eq!(
        read_fixture_record(&mut reader, RecordKind::Client),
        Ok(first.clone())
    );
    assert_eq!(reader.0.position(), first.len() as u64);
    assert_eq!(
        read_fixture_record(&mut reader, RecordKind::Client),
        Ok(second)
    );
    assert_eq!(
        read_fixture_record(&mut reader, RecordKind::Client),
        Err(FixtureReadError::Record(RecordError::Truncated))
    );
    for end in 0..first.len() {
        assert_eq!(
            read_fixture_record(&mut Cursor::new(&first[..end]), RecordKind::Client),
            Err(FixtureReadError::Record(RecordError::Truncated))
        );
    }
    let mut invalid = Cursor::new([u32::MAX.to_le_bytes().as_slice(), &[0; 8]].concat());
    assert_eq!(
        read_fixture_record(&mut invalid, RecordKind::Client),
        Err(FixtureReadError::Record(RecordError::Length))
    );
    assert_eq!(invalid.position(), 4);
}

#[test]
fn negotiation_selects_only_implemented_version_and_capabilities() {
    let offer = Offer {
        minimum_version: 1,
        maximum_version: u16::MAX,
        optional: 1 << 31,
        ..Offer::default()
    };
    let bytes = encode_offer(offer).unwrap();
    assert_eq!(decode_offer(&bytes), Ok(offer));
    let framed_offer = encode_record(RecordKind::Negotiation, &bytes).unwrap();
    let mut stream = RecordDecoder::new(RecordKind::Negotiation);
    assert_eq!(stream.push(&framed_offer[..3]).unwrap().payload, None);
    let decoded = stream.push(&framed_offer[3..]).unwrap().payload.unwrap();
    assert_eq!(decode_offer(&decoded), Ok(offer));
    let accepted = negotiate(offer).unwrap();
    assert_eq!(
        accepted,
        Accepted {
            version: 1,
            capabilities: CORE_CAPABILITIES
        }
    );
    let bytes = encode_accept(accepted).unwrap();
    assert_eq!(decode_accept(offer, &bytes), Ok(accepted));
    let framed_accept = encode_record(RecordKind::Negotiation, &bytes).unwrap();
    let decoded = stream.push(&framed_accept).unwrap().payload.unwrap();
    assert_eq!(decode_accept(offer, &decoded), Ok(accepted));
    let flexible = Offer {
        required: 0,
        optional: CORE_CAPABILITIES,
        ..Offer::default()
    };
    assert_eq!(negotiate(flexible), Ok(accepted));
}

#[test]
fn owned_input_capability_is_optional_and_required_fails_closed() {
    let optional = Offer {
        optional: CAP_OWNED_INPUT,
        ..Offer::default()
    };
    let accepted = negotiate(optional).unwrap();
    assert_eq!(accepted.capabilities, CORE_CAPABILITIES | CAP_OWNED_INPUT);
    let bytes = encode_accept(accepted).unwrap();
    assert_eq!(decode_accept(optional, &bytes), Ok(accepted));
    assert_eq!(
        decode_accept(Offer::default(), &bytes),
        Err(NegotiationError::InvalidAccept)
    );
    // An older compatible peer can decline a purely optional capability.
    let legacy = negotiate(Offer::default()).unwrap();
    let legacy_bytes = encode_accept(legacy).unwrap();
    assert_eq!(decode_accept(optional, &legacy_bytes), Ok(legacy));
    let required = Offer {
        required: CORE_CAPABILITIES | CAP_OWNED_INPUT,
        ..Offer::default()
    };
    assert_eq!(negotiate(required), Ok(accepted));
    assert_eq!(
        decode_accept(required, &legacy_bytes),
        Err(NegotiationError::InvalidAccept)
    );
    assert_eq!(
        encode_accept(Accepted {
            capabilities: CORE_CAPABILITIES | (1 << 31),
            ..legacy
        }),
        Err(NegotiationError::InvalidAccept)
    );
}

#[test]
fn owned_record_size_is_admitted_only_in_negotiated_record_mode() {
    let command = OwnedInput {
        entity: EntityId(1),
        generation: OwnershipGeneration(2),
        input: Input {
            sequence: 3,
            x: 1.0,
            y: 0.0,
        },
    };
    let payload = encode_owned_input(command).unwrap();
    assert_eq!(payload.len(), OWNED_INPUT_FRAME_BYTES);
    assert_eq!(
        encode_record(RecordKind::Client, &payload),
        Err(RecordError::Length)
    );
    let record = encode_record(RecordKind::ClientWithOwnership, &payload).unwrap();
    let mut legacy = RecordDecoder::new(RecordKind::Client);
    assert_eq!(legacy.push(&record[..4]), Err(RecordError::Length));
    for split in 0..record.len() {
        let mut decoder = RecordDecoder::new(RecordKind::ClientWithOwnership);
        assert!(decoder.push(&record[..split]).unwrap().payload.is_none());
        let progress = decoder.push(&record[split..]).unwrap();
        assert_eq!(decode_owned_input(&progress.payload.unwrap()), Ok(command));
        assert_eq!(progress.consumed, record.len() - split);
    }
    // Core records are still legal in the extended mode.
    let core = encode_client(ClientMessage::Resync).unwrap();
    assert_eq!(
        encode_record(RecordKind::ClientWithOwnership, &core),
        encode_record(RecordKind::Client, &core)
    );
}

#[test]
fn incompatible_offers_and_noncanonical_negotiation_fail_closed() {
    for (offer, error) in [
        (
            Offer {
                minimum_version: 2,
                maximum_version: 2,
                ..Offer::default()
            },
            NegotiationError::NoCommonVersion,
        ),
        (
            Offer {
                required: CORE_CAPABILITIES | (1 << 31),
                ..Offer::default()
            },
            NegotiationError::UnsupportedRequiredCapability,
        ),
        (
            Offer {
                required: CORE_CAPABILITIES & !CAP_RESYNC,
                ..Offer::default()
            },
            NegotiationError::MissingCoreCapability,
        ),
        (
            Offer {
                minimum_version: 0,
                ..Offer::default()
            },
            NegotiationError::InvalidOffer,
        ),
        (
            Offer {
                minimum_version: 2,
                ..Offer::default()
            },
            NegotiationError::InvalidOffer,
        ),
        (
            Offer {
                optional: CAP_RESYNC,
                ..Offer::default()
            },
            NegotiationError::InvalidOffer,
        ),
    ] {
        assert_eq!(negotiate(offer), Err(error));
    }
    let offer = Offer::default();
    let original = encode_offer(offer).unwrap();
    for length in 0..original.len() {
        assert_eq!(
            decode_offer(&original[..length]),
            Err(NegotiationError::Length)
        );
    }
    for index in [0, 4, 5, 6, 7] {
        let mut invalid = original;
        invalid[index] ^= 1;
        assert_eq!(decode_offer(&invalid), Err(NegotiationError::Header));
    }
    let mut accept = encode_accept(negotiate(offer).unwrap()).unwrap();
    accept[8] = 2;
    assert_eq!(
        decode_accept(offer, &accept),
        Err(NegotiationError::InvalidAccept)
    );
    accept[8] = 1;
    accept[12] ^= CAP_RESYNC as u8;
    assert_eq!(
        decode_accept(offer, &accept),
        Err(NegotiationError::InvalidAccept)
    );
    accept[10] = 1;
    assert_eq!(decode_accept(offer, &accept), Err(NegotiationError::Header));
}

#[test]
fn records_accept_every_split_and_emit_only_one_coalesced_payload() {
    let message = ClientMessage::Input(Input {
        sequence: 1,
        x: 1.0,
        y: 0.0,
    });
    let payload = encode_client(message).unwrap();
    let record = encode_record(RecordKind::Client, &payload).unwrap();
    for split in 0..record.len() {
        let mut decoder = RecordDecoder::new(RecordKind::Client);
        let first = decoder.push(&record[..split]).unwrap();
        assert_eq!(first.consumed, split);
        assert_eq!(first.payload, None);
        let second = decoder.push(&record[split..]).unwrap();
        assert_eq!(second.consumed, record.len() - split);
        assert_eq!(decode_client(&second.payload.unwrap()), Ok(message));
        assert_eq!(decoder.finish(), Ok(()));
        assert_eq!(decoder.push(&[]), Err(RecordError::Closed));
    }
    let ack = encode_client(ClientMessage::Acknowledge(9)).unwrap();
    let second = encode_record(RecordKind::Client, &ack).unwrap();
    let mut both = record.clone();
    both.extend(&second);
    let mut decoder = RecordDecoder::new(RecordKind::Client);
    let first = decoder.push(&both).unwrap();
    assert_eq!(first.consumed, record.len());
    assert_eq!(first.payload, Some(payload));
    let second = decoder.push(&both[first.consumed..]).unwrap();
    assert_eq!(second.payload, Some(ack));
    assert_eq!(decoder.finish(), Ok(()));
}

#[test]
fn decoder_rejects_invalid_lengths_before_payload_allocation_and_partial_eof() {
    for (kind, length) in [
        (RecordKind::Client, 0),
        (RecordKind::Client, 23),
        (RecordKind::Client, 25),
        (RecordKind::Server, 36),
        (RecordKind::Server, (MAX_FRAME_BYTES + 1) as u32),
        (RecordKind::Negotiation, 19),
        (RecordKind::Server, u32::MAX),
    ] {
        let mut decoder = RecordDecoder::new(kind);
        assert_eq!(
            decoder.push(&length.to_le_bytes()),
            Err(RecordError::Length)
        );
        assert_eq!(decoder.push(&[]), Err(RecordError::Closed));
        assert_eq!(decoder.finish(), Err(RecordError::Closed));
    }
    let record = encode_record(
        RecordKind::Client,
        &encode_client(ClientMessage::Resync).unwrap(),
    )
    .unwrap();
    for length in 1..record.len() {
        let mut decoder = RecordDecoder::new(RecordKind::Client);
        assert_eq!(decoder.push(&record[..length]).unwrap().payload, None);
        assert_eq!(decoder.finish(), Err(RecordError::Truncated));
        assert_eq!(decoder.push(&record), Err(RecordError::Closed));
    }
    let bytes = vec![0; MAX_FRAME_BYTES];
    let record = encode_record(RecordKind::Server, &bytes).unwrap();
    let mut decoder = RecordDecoder::new(RecordKind::Server);
    let mut emitted = 0;
    for chunk in record.chunks(17) {
        let progress = decoder.push(chunk).unwrap();
        if let Some(payload) = progress.payload {
            assert_eq!(payload, bytes);
            emitted += 1;
        }
        assert_eq!(progress.consumed, chunk.len());
    }
    assert_eq!(emitted, 1);
    assert_eq!(decoder.finish(), Ok(()));
}
