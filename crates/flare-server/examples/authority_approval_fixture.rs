//! Original finite test-only bridge for the Node Ed25519 approval fixture.
//! No external control listener or production activation; exits immediately.
use flare_core::{Vec3, MAX_ENTITIES};
use flare_server::authority::{
    recovery::{RecoveryDecision, RecoveryPin, MAX_PARKED_BYTES},
    registry::{claim_registered_recovery, initialize_registry, RegistryDecision, RegistryHead},
    AuthorityIdentity, AuthorityStatus, HandoverIdentity, LocalAuthority,
};
use std::{
    io::{self, Read},
    path::PathBuf,
};

const WORLD: u64 = 9_007_199_254_740_993;
const IDENTITY: HandoverIdentity = HandoverIdentity {
    source: AuthorityIdentity {
        world: WORLD,
        instance: 10,
        epoch: 1,
    },
    destination: 20,
    next_epoch: 2,
    captured_tick: 1,
};

fn run() -> Result<(), String> {
    let mut args = std::env::args_os().skip(1);
    let command = args.next().ok_or("missing command")?;
    let root = PathBuf::from(args.next().ok_or("missing trusted fixture root")?);
    let text = |arg: Option<std::ffi::OsString>| {
        arg.and_then(|v| v.into_string().ok())
            .ok_or("missing or invalid argument".to_owned())
    };
    if command == "prepare" {
        let count = match text(args.next())?.as_str() {
            "small" => 1,
            "max" => MAX_ENTITIES,
            _ => return Err("invalid fixture size".into()),
        };
        if args.next().is_some() {
            return Err("unexpected argument".into());
        }
        let (mut owner, active) = LocalAuthority::new(WORLD, 10).map_err(|e| format!("{e:?}"))?;
        for i in 0..count {
            owner
                .spawn_object(&active, (i % 4) as u32, Vec3::default())
                .map_err(|e| format!("{e:?}"))?;
        }
        owner.tick(&active).map_err(|e| format!("{e:?}"))?;
        let handover = owner.prepare(&active, 20).map_err(|e| format!("{e:?}"))?;
        assert_eq!(handover.identity(), IDENTITY);
        let pin = owner.park(&handover, &root).map_err(|e| format!("{e:?}"))?;
        println!(
            "prepared checkpoint_bytes={} crc32={}",
            pin.checkpoint_bytes, pin.checkpoint_crc32
        );
    } else if command == "registry-init" {
        if args.next().is_some() {
            return Err("unexpected argument".into());
        }
        initialize_registry(&root, IDENTITY.source).map_err(|e| format!("{e:?}"))?;
        println!("registry initialized epoch=1");
    } else if command == "recover" || command == "recover-registered" {
        let decision = match text(args.next())?.as_str() {
            "commit" => RecoveryDecision::Commit,
            "abort" => RecoveryDecision::Abort,
            _ => return Err("invalid recovery decision".into()),
        };
        let checkpoint_bytes = text(args.next())?
            .parse()
            .map_err(|_| "invalid checkpoint length")?;
        let checkpoint_crc32 = text(args.next())?
            .parse()
            .map_err(|_| "invalid checkpoint CRC")?;
        let registry = if command == "recover-registered" {
            let path = PathBuf::from(args.next().ok_or("missing registry fixture root")?);
            let hex = text(args.next())?;
            if hex.len() != 64
                || !hex
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            {
                return Err("invalid digest pointer".into());
            }
            let mut digest = [0; 32];
            for (i, byte) in digest.iter_mut().enumerate() {
                *byte = u8::from_str_radix(&hex[2 * i..2 * i + 2], 16)
                    .map_err(|_| "invalid digest pointer")?;
            }
            Some((path, digest))
        } else {
            None
        };
        if args.next().is_some() {
            return Err("unexpected argument".into());
        }
        let expected = RecoveryPin {
            handover: IDENTITY,
            checkpoint_bytes,
            checkpoint_crc32,
        };
        let mut captured = Vec::new();
        io::stdin()
            .lock()
            .take(MAX_PARKED_BYTES as u64 + 1)
            .read_to_end(&mut captured)
            .map_err(|e| e.to_string())?;
        let (mut owner, active) = if let Some((registry, record_sha256)) = registry {
            let head = RegistryHead {
                identity: IDENTITY.source,
                last_decision: None,
            };
            let proposal = RegistryDecision {
                recovery: expected,
                record_sha256,
                decision,
            };
            let claimed = claim_registered_recovery(
                &registry,
                IDENTITY.source,
                head,
                &root,
                proposal,
                &captured,
            )
            .map_err(|e| format!("{e:?}"))?;
            assert_eq!(claimed.status(), AuthorityStatus::Quiesced(IDENTITY));
            claimed.finish().map_err(|e| format!("{e:?}"))?
        } else {
            let claimed =
                LocalAuthority::recover_parked_exact(&root, expected, &captured, decision)
                    .map_err(|e| format!("{e:?}"))?;
            assert_eq!(claimed.status(), AuthorityStatus::Quiesced(IDENTITY));
            claimed.finish().map_err(|e| format!("{e:?}"))?
        };
        let world = owner.world(&active).map_err(|e| format!("{e:?}"))?;
        println!(
            "recovered instance={} epoch={} tick={} records={}",
            active.identity().instance,
            active.identity().epoch,
            world.tick(),
            world.entities().len()
        );
        owner.close(&active).map_err(|e| format!("{e:?}"))?;
    } else {
        return Err("invalid fixture command".into());
    }
    Ok(())
}

fn main() -> Result<(), String> {
    run()
}
