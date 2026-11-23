//! Bounded, loopback-only TCP development harness for the multiplayer core.
//!
//! This transport deliberately exposes no public listener: it has guest identities,
//! no encryption and no account authentication. Production transport is a separate ADR.

use std::collections::VecDeque;
use std::io::{self, Read, Write};
use std::net::{Shutdown, SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use flaremp_core::{
    EntityId, Error as WorldError, Input, SessionId, Snapshot, Vec3, World, TICK_HZ,
};
use flaremp_protocol::{
    decode_client, decode_server, encode_client, encode_server, ClientMessage, RejectCode,
    ServerMessage, MAX_ENTITIES, MAX_FRAME_LEN, PROTOCOL_VERSION,
};

const MAX_CONNECTIONS: usize = MAX_ENTITIES;
const MAX_ACCEPTS_PER_TICK: usize = 8;
const MAX_MESSAGES_PER_TICK: usize = 32;
const READ_BUDGET: usize = 4096;
const WRITE_BUDGET: usize = 16 * 1024;
const MAX_QUEUED_BYTES: usize = 64 * 1024;
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(5);
const IDLE_TIMEOUT: Duration = Duration::from_secs(10);
const CLOSE_TIMEOUT: Duration = Duration::from_secs(1);

fn invalid(message: impl ToString) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.to_string())
}

fn require_loopback(address: SocketAddr) -> io::Result<()> {
    if !address.ip().is_loopback() {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "FLAREMP's development transport only permits loopback addresses",
        ));
    }
    Ok(())
}

struct Connection {
    stream: TcpStream,
    session: Option<SessionId>,
    input: Vec<u8>,
    output: VecDeque<Vec<u8>>,
    output_offset: usize,
    queued_bytes: usize,
    connected_at: Instant,
    last_activity: Instant,
    closing_at: Option<Instant>,
    dead: bool,
}

impl Connection {
    fn new(stream: TcpStream) -> io::Result<Self> {
        stream.set_nonblocking(true)?;
        stream.set_nodelay(true)?;
        let now = Instant::now();
        Ok(Self {
            stream,
            session: None,
            input: Vec::new(),
            output: VecDeque::new(),
            output_offset: 0,
            queued_bytes: 0,
            connected_at: now,
            last_activity: now,
            closing_at: None,
            dead: false,
        })
    }

    fn queue(&mut self, message: &ServerMessage) -> io::Result<()> {
        let frame = encode_server(message).map_err(invalid)?;
        if self.queued_bytes + frame.len() > MAX_QUEUED_BYTES {
            return Err(invalid("slow consumer exceeded its outbound budget"));
        }
        self.queued_bytes += frame.len();
        self.output.push_back(frame);
        Ok(())
    }

    fn reject(&mut self, code: RejectCode) {
        if self.closing_at.is_none() {
            if self.queue(&ServerMessage::Rejected { code }).is_err() {
                self.dead = true;
            }
            self.closing_at = Some(Instant::now());
        }
    }

    fn read_messages(&mut self) -> io::Result<Vec<ClientMessage>> {
        let mut buffer = [0_u8; 1024];
        let mut read = 0;
        while read < READ_BUDGET {
            match self.stream.read(&mut buffer) {
                Ok(0) => return Err(io::ErrorKind::UnexpectedEof.into()),
                Ok(size) => {
                    if self.input.len() + size > MAX_FRAME_LEN + 4 {
                        return Err(invalid("inbound buffer budget exceeded"));
                    }
                    self.input.extend_from_slice(&buffer[..size]);
                    read += size;
                }
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => break,
                Err(error) if error.kind() == io::ErrorKind::Interrupted => break,
                Err(error) => return Err(error),
            }
        }
        let mut messages = Vec::new();
        while self.input.len() >= 4 && messages.len() < MAX_MESSAGES_PER_TICK {
            let size = u32::from_le_bytes(self.input[..4].try_into().expect("four bytes")) as usize;
            if size == 0 || size > MAX_FRAME_LEN {
                return Err(invalid("invalid frame length"));
            }
            if self.input.len() < size + 4 {
                break;
            }
            let message = decode_client(&self.input[4..size + 4]).map_err(invalid)?;
            self.input.drain(..size + 4);
            messages.push(message);
        }
        Ok(messages)
    }

    fn flush(&mut self) -> io::Result<()> {
        let mut written = 0;
        while written < WRITE_BUDGET {
            let Some(frame) = self.output.front() else {
                break;
            };
            let end = frame.len().min(self.output_offset + WRITE_BUDGET - written);
            match self.stream.write(&frame[self.output_offset..end]) {
                Ok(0) => return Err(io::ErrorKind::WriteZero.into()),
                Ok(size) => {
                    written += size;
                    self.output_offset += size;
                    self.queued_bytes -= size;
                    if self.output_offset == frame.len() {
                        self.output.pop_front();
                        self.output_offset = 0;
                    }
                }
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => break,
                Err(error) if error.kind() == io::ErrorKind::Interrupted => break,
                Err(error) => return Err(error),
            }
        }
        Ok(())
    }
}

/// Single-writer server. Network I/O is nonblocking and bounded per tick/client.
pub struct Server {
    listener: TcpListener,
    world: World,
    connections: Vec<Connection>,
    next_guest: u64,
}

impl Server {
    pub fn bind(address: SocketAddr) -> io::Result<Self> {
        require_loopback(address)?;
        let listener = TcpListener::bind(address)?;
        listener.set_nonblocking(true)?;
        Ok(Self {
            listener,
            world: World::with_capacity(MAX_CONNECTIONS),
            connections: Vec::new(),
            next_guest: 0,
        })
    }

    pub fn local_addr(&self) -> io::Result<SocketAddr> {
        self.listener.local_addr()
    }

    /// Run until `stop` is set or an optional tick budget expires.
    /// Overruns drop wall-clock debt instead of performing unbounded catch-up work.
    pub fn run(&mut self, stop: &AtomicBool, max_ticks: Option<u64>) -> io::Result<()> {
        let interval = Duration::from_secs_f64(1.0 / f64::from(TICK_HZ));
        let mut deadline = Instant::now();
        let mut ticks = 0_u64;
        while !stop.load(Ordering::Relaxed) && max_ticks.is_none_or(|limit| ticks < limit) {
            self.tick()?;
            ticks = ticks
                .checked_add(1)
                .ok_or_else(|| invalid("tick counter exhausted"))?;
            deadline += interval;
            let now = Instant::now();
            if deadline > now {
                thread::sleep(deadline - now);
            } else {
                deadline = now;
            }
        }
        for connection in &mut self.connections {
            connection.dead = true;
        }
        self.cleanup();
        Ok(())
    }

    fn tick(&mut self) -> io::Result<()> {
        for _ in 0..MAX_ACCEPTS_PER_TICK {
            match self.listener.accept() {
                Ok((stream, address)) => {
                    if !address.ip().is_loopback() || self.connections.len() >= MAX_CONNECTIONS {
                        let _ = stream.shutdown(Shutdown::Both);
                        continue;
                    }
                    // One failed socket setup must not stop the world.
                    if let Ok(connection) = Connection::new(stream) {
                        self.connections.push(connection);
                    }
                }
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => break,
                Err(error) if error.kind() == io::ErrorKind::Interrupted => break,
                Err(error) => return Err(error),
            }
        }

        for connection in &mut self.connections {
            if connection.closing_at.is_some() {
                continue;
            }
            let timed_out = if connection.session.is_none() {
                connection.connected_at.elapsed() >= HANDSHAKE_TIMEOUT
            } else {
                connection.last_activity.elapsed() >= IDLE_TIMEOUT
            };
            if timed_out {
                connection.dead = true;
                continue;
            }
            match connection.read_messages() {
                Ok(messages) => {
                    for message in messages {
                        if connection.dead || connection.closing_at.is_some() {
                            break;
                        }
                        if Self::handle_message(
                            &mut self.world,
                            &mut self.next_guest,
                            connection,
                            message,
                        )
                        .is_err()
                        {
                            connection.dead = true;
                        }
                    }
                }
                Err(error) if error.kind() == io::ErrorKind::InvalidData => {
                    connection.reject(RejectCode::Malformed);
                }
                Err(_) => connection.dead = true,
            }
        }
        // Disconnect removes pending input before this world step.
        self.cleanup();
        self.world.step().map_err(invalid)?;

        for connection in &mut self.connections {
            if connection.closing_at.is_none() {
                if let Some(session) = connection.session {
                    let snapshot = self.world.snapshot(session).map_err(invalid)?;
                    if connection
                        .queue(&ServerMessage::Snapshot(snapshot))
                        .is_err()
                    {
                        connection.dead = true;
                    }
                }
            }
            if connection.flush().is_err() {
                connection.dead = true;
            }
            if let Some(started) = connection.closing_at {
                if connection.output.is_empty() || started.elapsed() >= CLOSE_TIMEOUT {
                    connection.dead = true;
                }
            }
        }
        self.cleanup();
        Ok(())
    }

    fn handle_message(
        world: &mut World,
        next_guest: &mut u64,
        connection: &mut Connection,
        message: ClientMessage,
    ) -> io::Result<()> {
        match message {
            ClientMessage::Hello { protocol_version } if connection.session.is_none() => {
                if protocol_version != PROTOCOL_VERSION {
                    connection.reject(RejectCode::VersionMismatch);
                    return Ok(());
                }
                *next_guest = next_guest
                    .checked_add(1)
                    .ok_or_else(|| invalid("guest IDs exhausted"))?;
                // Guest identity, dimension and initial position are always assigned by the server.
                let position = Vec3 {
                    x: ((*next_guest - 1) % 16) as f32 * 4.0,
                    y: 0.0,
                    z: 0.0,
                };
                match world.connect(*next_guest, position, 0) {
                    Ok(session) => {
                        connection.session = Some(session);
                        let snapshot = world.snapshot(session).map_err(invalid)?;
                        connection.queue(&ServerMessage::Welcome {
                            protocol_version: PROTOCOL_VERSION,
                            entity: snapshot.self_entity,
                            tick_hz: TICK_HZ,
                        })?;
                        connection.queue(&ServerMessage::Snapshot(snapshot))?;
                        connection.last_activity = Instant::now();
                    }
                    Err(WorldError::CapacityReached) => connection.reject(RejectCode::Capacity),
                    Err(error) => return Err(invalid(error)),
                }
            }
            ClientMessage::Input(input) if connection.session.is_some() => {
                let session = connection.session.expect("guarded session");
                match world.submit(session, input) {
                    Ok(()) => connection.last_activity = Instant::now(),
                    Err(WorldError::StaleInput) => {} // Duplicate input cannot advance the player twice.
                    Err(_) => connection.reject(RejectCode::InvalidInput),
                }
            }
            ClientMessage::Disconnect => connection.dead = true,
            _ => connection.reject(RejectCode::InvalidState),
        }
        Ok(())
    }

    fn cleanup(&mut self) {
        let mut index = 0;
        while index < self.connections.len() {
            let connection = &mut self.connections[index];
            // A closing socket may flush its rejection, but loses simulation rights
            // immediately, including any input already accepted in this tick.
            if connection.dead || connection.closing_at.is_some() {
                if let Some(session) = connection.session.take() {
                    let _ = self.world.disconnect(session);
                }
            }
            if self.connections[index].dead {
                let connection = self.connections.swap_remove(index);
                let _ = connection.stream.shutdown(Shutdown::Both);
            } else {
                index += 1;
            }
        }
    }
}

/// Blocking headless test client. All reads/writes have finite socket timeouts.
pub struct Client {
    stream: TcpStream,
    entity: EntityId,
}

impl Client {
    pub fn connect(address: SocketAddr) -> io::Result<Self> {
        require_loopback(address)?;
        let mut stream = TcpStream::connect_timeout(&address, Duration::from_secs(2))?;
        stream.set_nodelay(true)?;
        stream.set_read_timeout(Some(Duration::from_secs(2)))?;
        stream.set_write_timeout(Some(Duration::from_secs(2)))?;
        let frame = encode_client(&ClientMessage::Hello {
            protocol_version: PROTOCOL_VERSION,
        })
        .map_err(invalid)?;
        stream.write_all(&frame)?;
        match read_server_message(&mut stream)? {
            ServerMessage::Welcome {
                protocol_version,
                entity,
                tick_hz,
            } if protocol_version == PROTOCOL_VERSION && tick_hz == TICK_HZ => {
                Ok(Self { stream, entity })
            }
            other => Err(invalid(format!("unexpected handshake: {other:?}"))),
        }
    }

    pub fn entity(&self) -> EntityId {
        self.entity
    }

    pub fn send_input(&mut self, input: Input) -> io::Result<()> {
        let frame = encode_client(&ClientMessage::Input(input)).map_err(invalid)?;
        self.stream.write_all(&frame)
    }

    pub fn receive_snapshot(&mut self) -> io::Result<Snapshot> {
        self.receive_snapshot_until(Instant::now() + Duration::from_secs(2))
    }

    /// An error after consuming a partial frame is fatal: discard this client.
    pub fn receive_snapshot_until(&mut self, deadline: Instant) -> io::Result<Snapshot> {
        match read_server_message_until(&mut self.stream, deadline)? {
            ServerMessage::Snapshot(snapshot) if snapshot.self_entity == self.entity => {
                Ok(snapshot)
            }
            other => Err(invalid(format!("unexpected session message: {other:?}"))),
        }
    }

    pub fn disconnect(mut self) -> io::Result<()> {
        let frame = encode_client(&ClientMessage::Disconnect).map_err(invalid)?;
        self.stream.write_all(&frame)?;
        self.stream.shutdown(Shutdown::Write)
    }
}

/// Read exactly one bounded server frame. Useful for protocol-negative integration tests.
pub fn read_server_message(stream: &mut TcpStream) -> io::Result<ServerMessage> {
    read_server_message_until(stream, Instant::now() + Duration::from_secs(2))
}

fn read_server_message_until(
    stream: &mut TcpStream,
    deadline: Instant,
) -> io::Result<ServerMessage> {
    let mut prefix = [0_u8; 4];
    read_exact_until(stream, &mut prefix, deadline)?;
    let size = u32::from_le_bytes(prefix) as usize;
    if size == 0 || size > MAX_FRAME_LEN {
        return Err(invalid("invalid server frame length"));
    }
    let mut payload = vec![0; size];
    read_exact_until(stream, &mut payload, deadline)?;
    decode_server(&payload).map_err(invalid)
}

fn read_exact_until(
    stream: &mut TcpStream,
    mut buffer: &mut [u8],
    deadline: Instant,
) -> io::Result<()> {
    while !buffer.is_empty() {
        let remaining = deadline
            .checked_duration_since(Instant::now())
            .filter(|duration| !duration.is_zero())
            .ok_or_else(|| io::Error::from(io::ErrorKind::TimedOut))?;
        stream.set_read_timeout(Some(remaining))?;
        match stream.read(buffer) {
            Ok(0) => return Err(io::ErrorKind::UnexpectedEof.into()),
            Ok(size) => buffer = &mut buffer[size..],
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                ) =>
            {
                return Err(io::ErrorKind::TimedOut.into());
            }
            Err(error) => return Err(error),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejection_removes_pending_simulation_before_output_drains() {
        let mut server = Server::bind("127.0.0.1:0".parse().unwrap()).unwrap();
        let _peer = TcpStream::connect(server.local_addr().unwrap()).unwrap();
        let (socket, _) = server.listener.accept().unwrap();
        let mut connection = Connection::new(socket).unwrap();
        Server::handle_message(
            &mut server.world,
            &mut server.next_guest,
            &mut connection,
            ClientMessage::Hello {
                protocol_version: PROTOCOL_VERSION,
            },
        )
        .unwrap();
        let session = connection.session.unwrap();
        Server::handle_message(
            &mut server.world,
            &mut server.next_guest,
            &mut connection,
            ClientMessage::Input(Input {
                seq: 1,
                direction: Vec3 {
                    x: 1.0,
                    y: 0.0,
                    z: 0.0,
                },
            }),
        )
        .unwrap();
        Server::handle_message(
            &mut server.world,
            &mut server.next_guest,
            &mut connection,
            ClientMessage::Hello {
                protocol_version: PROTOCOL_VERSION,
            },
        )
        .unwrap();
        server.connections.push(connection);
        server.cleanup();
        assert_eq!(server.world.active_players(), 0);
        assert_eq!(
            server.world.snapshot(session),
            Err(WorldError::UnknownSession)
        );
        assert!(server.connections[0].session.is_none());
        assert!(!server.connections[0].output.is_empty());
        server.world.step().unwrap();
        assert_eq!(server.world.active_players(), 0);
    }

    #[test]
    fn a_dripping_peer_cannot_extend_the_complete_frame_deadline() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let mut reader = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let (mut writer, _) = listener.accept().unwrap();
        let worker = thread::spawn(move || {
            for _ in 0..30 {
                if writer.write_all(&[0]).is_err() {
                    break;
                }
                thread::sleep(Duration::from_millis(20));
            }
        });
        let started = Instant::now();
        let mut bytes = [0_u8; 100];
        let result = read_exact_until(
            &mut reader,
            &mut bytes,
            started + Duration::from_millis(100),
        );
        assert_eq!(result.unwrap_err().kind(), io::ErrorKind::TimedOut);
        assert!(started.elapsed() < Duration::from_secs(2));
        drop(reader);
        worker.join().unwrap();
    }

    #[test]
    fn slow_consumer_cannot_grow_the_outbound_queue_without_bound() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let _peer = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let (socket, _) = listener.accept().unwrap();
        let mut connection = Connection::new(socket).unwrap();
        let mut refused = false;
        for _ in 0..MAX_QUEUED_BYTES {
            if connection
                .queue(&ServerMessage::Rejected {
                    code: RejectCode::Capacity,
                })
                .is_err()
            {
                refused = true;
                break;
            }
        }
        assert!(refused);
        assert!(connection.queued_bytes <= MAX_QUEUED_BYTES);
    }
}
