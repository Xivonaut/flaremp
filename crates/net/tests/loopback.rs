use std::io::Write;
use std::net::{SocketAddr, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::Duration;

use flaremp_core::{Input, Snapshot, Vec3};
use flaremp_net::{read_server_message, Client, Server};
use flaremp_protocol::{
    encode_client, ClientMessage, RejectCode, ServerMessage, MAX_FRAME_LEN, PROTOCOL_VERSION,
};

struct RunningServer {
    address: SocketAddr,
    stop: Arc<AtomicBool>,
    worker: Option<JoinHandle<std::io::Result<()>>>,
}

impl RunningServer {
    fn start() -> Self {
        let mut server = Server::bind("127.0.0.1:0".parse().unwrap()).unwrap();
        let address = server.local_addr().unwrap();
        let stop = Arc::new(AtomicBool::new(false));
        let thread_stop = stop.clone();
        let worker = thread::spawn(move || server.run(&thread_stop, Some(300)));
        Self {
            address,
            stop,
            worker: Some(worker),
        }
    }

    fn raw(&self) -> TcpStream {
        let stream = TcpStream::connect(self.address).unwrap();
        stream.set_nodelay(true).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        stream
            .set_write_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        stream
    }
}

impl Drop for RunningServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(worker) = self.worker.take() {
            let result = worker.join();
            if !thread::panicking() {
                result
                    .expect("server worker panicked")
                    .expect("server failed");
            }
        }
    }
}

fn until(client: &mut Client, check: impl Fn(&Snapshot) -> bool) -> Snapshot {
    for _ in 0..60 {
        let snapshot = client.receive_snapshot().unwrap();
        if check(&snapshot) {
            return snapshot;
        }
    }
    panic!("expected state did not arrive within 60 snapshots");
}

#[test]
fn two_real_connections_share_server_validated_movement() {
    let server = RunningServer::start();
    let mut first = Client::connect(server.address).unwrap();
    let mut second = Client::connect(server.address).unwrap();
    let first_id = first.entity();
    let second_id = second.entity();
    assert_ne!(first_id, second_id);
    first
        .send_input(Input {
            seq: 1,
            direction: Vec3 {
                x: 1.0,
                y: 0.0,
                z: 0.0,
            },
        })
        .unwrap();
    second
        .send_input(Input {
            seq: 1,
            direction: Vec3 {
                x: -1.0,
                y: 0.0,
                z: 0.0,
            },
        })
        .unwrap();
    let moved = |snapshot: &Snapshot| {
        snapshot.last_processed_input == 1
            && snapshot
                .entities
                .iter()
                .any(|entity| entity.id == first_id && entity.position.x > 0.0)
            && snapshot
                .entities
                .iter()
                .any(|entity| entity.id == second_id && entity.position.x < 4.0)
    };
    let a = until(&mut first, moved);
    let b = until(&mut second, moved);
    assert_eq!(a.entities, b.entities);
    assert_eq!(a.entities.len(), 2);
    assert!((a.entities[0].position.x - 8.0 / 30.0).abs() < 0.0001);

    // Repeated sequence numbers do not cause extra movement.
    first
        .send_input(Input {
            seq: 1,
            direction: Vec3 {
                x: 1.0,
                y: 0.0,
                z: 0.0,
            },
        })
        .unwrap();
    let later = until(&mut first, |snapshot| snapshot.tick > a.tick + 2);
    assert_eq!(a.entities, later.entities);
}

#[test]
fn disconnected_player_is_removed_from_the_other_clients_world() {
    let server = RunningServer::start();
    let mut first = Client::connect(server.address).unwrap();
    let second = Client::connect(server.address).unwrap();
    let departed = second.entity();
    until(&mut first, |snapshot| snapshot.entities.len() == 2);
    second.disconnect().unwrap();
    let snapshot = until(&mut first, |snapshot| snapshot.entities.len() == 1);
    assert_eq!(snapshot.left, vec![departed]);
    assert_eq!(snapshot.entities[0].id, first.entity());
}

#[test]
fn wrong_version_is_rejected_without_disrupting_other_players() {
    let server = RunningServer::start();
    let mut raw = server.raw();
    raw.write_all(
        &encode_client(&ClientMessage::Hello {
            protocol_version: PROTOCOL_VERSION + 1,
        })
        .unwrap(),
    )
    .unwrap();
    assert_eq!(
        read_server_message(&mut raw).unwrap(),
        ServerMessage::Rejected {
            code: RejectCode::VersionMismatch
        }
    );
    let mut client = Client::connect(server.address).unwrap();
    assert_eq!(client.receive_snapshot().unwrap().entities.len(), 1);
}

#[test]
fn input_before_handshake_cannot_create_or_move_a_player() {
    let server = RunningServer::start();
    let mut raw = server.raw();
    raw.write_all(
        &encode_client(&ClientMessage::Input(Input {
            seq: 1,
            direction: Vec3::default(),
        }))
        .unwrap(),
    )
    .unwrap();
    assert_eq!(
        read_server_message(&mut raw).unwrap(),
        ServerMessage::Rejected {
            code: RejectCode::InvalidState
        }
    );
    let mut client = Client::connect(server.address).unwrap();
    assert_eq!(client.receive_snapshot().unwrap().entities.len(), 1);
}

#[test]
fn oversized_announced_frame_is_rejected_before_payload_arrives() {
    let server = RunningServer::start();
    let mut raw = server.raw();
    raw.write_all(&((MAX_FRAME_LEN + 1) as u32).to_le_bytes())
        .unwrap();
    assert_eq!(
        read_server_message(&mut raw).unwrap(),
        ServerMessage::Rejected {
            code: RejectCode::Malformed
        }
    );
    let mut client = Client::connect(server.address).unwrap();
    assert_eq!(client.receive_snapshot().unwrap().entities.len(), 1);
}

#[test]
fn fragmented_handshake_is_reassembled() {
    let server = RunningServer::start();
    let mut raw = server.raw();
    let frame = encode_client(&ClientMessage::Hello {
        protocol_version: PROTOCOL_VERSION,
    })
    .unwrap();
    raw.write_all(&frame[..2]).unwrap();
    thread::sleep(Duration::from_millis(70));
    raw.write_all(&frame[2..5]).unwrap();
    thread::sleep(Duration::from_millis(70));
    raw.write_all(&frame[5..]).unwrap();
    assert!(matches!(
        read_server_message(&mut raw).unwrap(),
        ServerMessage::Welcome { .. }
    ));
}

#[test]
fn public_network_addresses_are_refused() {
    assert!(Server::bind("0.0.0.0:0".parse().unwrap()).is_err());
    assert!(Server::bind("[::]:0".parse().unwrap()).is_err());
    assert!(Client::connect("192.0.2.1:7777".parse().unwrap()).is_err());
}
