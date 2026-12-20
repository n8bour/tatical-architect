//! Persistent TCP line-protocol client for the in-game FM27 BepInEx bridge (`127.0.0.1:27029`).
//!
//! Protocol: one `\n`-delimited line per request, one `\n`-delimited line per reply.
//! Local loopback (`127.0.0.1`) only. Automatically reconnects once if a connection drops.

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};
use thiserror::Error;

/// Typed errors returned by [`BridgeClient`] and [`bridge_call`].
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum BridgeClientError {
    #[error("Invalid bridge command")]
    InvalidCommand,
    #[error("Bridge is not responding (is FM27 open with the plugin installed?)")]
    NotResponding,
    #[error("Bridge did not reply: timeout")]
    Timeout,
    #[error("Bridge did not reply: connection closed")]
    Closed,
    #[error("Bridge did not reply: reply too large")]
    ReplyTooLarge,
    #[error("Bridge did not reply: {0}")]
    Io(String),
    #[error("Bridge client lock poisoned: {0}")]
    LockPoisoned(String),
}

/// Returns `true` for bridge protocol verbs that mutate in-game state or plugin flags
/// and must never be blindly re-sent after a read timeout.
pub fn is_mutating_cmd(cmd: &str) -> bool {
    let verb = cmd.split_whitespace().next().unwrap_or("");
    matches!(
        verb.to_ascii_uppercase().as_str(),
        "SENDJ" | "WRITE" | "WRITEUI" | "SETDATA" | "DATAHOOK" | "RECORD" | "SEQ" | "TAPON"
    )
}

enum RoundtripErr {
    StaleBeforeSend,
    Closed,
    Timeout,
    ReplyTooLarge,
    Io(String),
}

impl From<RoundtripErr> for BridgeClientError {
    fn from(e: RoundtripErr) -> Self {
        match e {
            RoundtripErr::StaleBeforeSend | RoundtripErr::Closed => BridgeClientError::Closed,
            RoundtripErr::Timeout => BridgeClientError::Timeout,
            RoundtripErr::ReplyTooLarge => BridgeClientError::ReplyTooLarge,
            RoundtripErr::Io(msg) => BridgeClientError::Io(msg),
        }
    }
}

/// Default loopback TCP port used by `TacticalBibleBridge.dll`.
pub const BRIDGE_PORT: u16 = 27029;

/// Maximum single-command byte length allowed on the line protocol.
pub const MAX_CMD_LEN: usize = 2_000_000;

/// Maximum single-reply byte length allowed on the line protocol.
pub const MAX_REPLY_LEN: usize = 16 * 1024 * 1024;

const CONNECT_TIMEOUT: Duration = Duration::from_millis(600);
const WRITE_TIMEOUT: Duration = Duration::from_secs(5);

/// Validates that a bridge command is single-line and within the 2 MB protocol cap.
pub fn validate_cmd(cmd: &str) -> Result<(), BridgeClientError> {
    if cmd.contains('\n') || cmd.contains('\r') || cmd.len() > MAX_CMD_LEN {
        return Err(BridgeClientError::InvalidCommand);
    }
    Ok(())
}

/// Stateful, thread-safe persistent TCP client for the FM27 Bridge.
pub struct BridgeClient {
    addr: SocketAddr,
    conn: Mutex<Option<TcpStream>>,
}

impl BridgeClient {
    pub fn new(addr: SocketAddr) -> Self {
        Self {
            addr,
            conn: Mutex::new(None),
        }
    }

    pub fn loopback(port: u16) -> Self {
        Self::new(SocketAddr::from(([127, 0, 0, 1], port)))
    }

    fn connect(&self) -> Option<TcpStream> {
        let s = TcpStream::connect_timeout(&self.addr, CONNECT_TIMEOUT).ok()?;
        let _ = s.set_nodelay(true);
        Some(s)
    }

    fn roundtrip(stream: &mut TcpStream, cmd: &str, timeout_ms: u64) -> Result<String, RoundtripErr> {
        let deadline = Instant::now() + Duration::from_millis(timeout_ms);
        let _ = stream.set_write_timeout(Some(WRITE_TIMEOUT));
        let map_write_err = |e: std::io::Error| {
            if matches!(
                e.kind(),
                std::io::ErrorKind::BrokenPipe
                    | std::io::ErrorKind::ConnectionReset
                    | std::io::ErrorKind::ConnectionAborted
            ) {
                RoundtripErr::StaleBeforeSend
            } else {
                RoundtripErr::Io(e.to_string())
            }
        };
        stream.write_all(cmd.as_bytes()).map_err(map_write_err)?;
        stream.write_all(b"\n").map_err(map_write_err)?;

        let mut buf: Vec<u8> = Vec::new();
        let mut chunk = [0u8; 4096];
        loop {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Err(RoundtripErr::Timeout);
            }
            let _ = stream.set_read_timeout(Some(remaining));
            let n = match stream.read(&mut chunk) {
                Ok(n) => n,
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(e)
                    if matches!(
                        e.kind(),
                        std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock
                    ) =>
                {
                    return Err(RoundtripErr::Timeout);
                }
                // Windows reports a peer that closed with our command unread as a reset, not EOF.
                Err(e)
                    if matches!(
                        e.kind(),
                        std::io::ErrorKind::ConnectionReset | std::io::ErrorKind::ConnectionAborted
                    ) =>
                {
                    return Err(RoundtripErr::Closed);
                }
                Err(e) => return Err(RoundtripErr::Io(e.to_string())),
            };
            if n == 0 {
                return Err(RoundtripErr::Closed);
            }
            if buf.len() + n > MAX_REPLY_LEN {
                return Err(RoundtripErr::ReplyTooLarge);
            }
            buf.extend_from_slice(&chunk[..n]);
            if buf.ends_with(b"\n") {
                break;
            }
        }
        Ok(String::from_utf8_lossy(&buf)
            .trim_end_matches(['\r', '\n'])
            .to_string())
    }

    /// Sends one command line and returns the response line (without trailing `\r\n`).
    /// Reconnects once only when safe: on a stale socket before sending, or on EOF (or a reset
    /// by the peer) for read-only commands. Never retries timed-out commands (avoids double
    /// in-game writes).
    pub fn call(&self, cmd: &str, timeout_ms: u64) -> Result<String, BridgeClientError> {
        validate_cmd(cmd)?;
        let mutating = is_mutating_cmd(cmd);
        let mut guard = self
            .conn
            .lock()
            .map_err(|e| BridgeClientError::LockPoisoned(e.to_string()))?;
        for attempt in 0..2 {
            if guard.is_none() {
                *guard = self.connect();
                if guard.is_none() {
                    return Err(BridgeClientError::NotResponding);
                }
            }
            match Self::roundtrip(guard.as_mut().unwrap(), cmd, timeout_ms) {
                Ok(reply) => return Ok(reply),
                Err(err) => {
                    *guard = None;
                    let can_retry = attempt == 0
                        && match err {
                            RoundtripErr::StaleBeforeSend => true,
                            RoundtripErr::Closed => !mutating,
                            _ => false,
                        };
                    if !can_retry {
                        return Err(err.into());
                    }
                }
            }
        }
        Err(BridgeClientError::NotResponding)
    }

    /// Drops the cached TCP connection (if any).
    pub fn disconnect(&self) {
        if let Ok(mut guard) = self.conn.lock() {
            *guard = None;
        }
    }
}

static DEFAULT_CLIENT: OnceLock<BridgeClient> = OnceLock::new();

/// Returns the process-wide default client connected to `127.0.0.1:27029`.
pub fn default_client() -> &'static BridgeClient {
    DEFAULT_CLIENT.get_or_init(|| BridgeClient::loopback(BRIDGE_PORT))
}

/// Sends a command to the default `127.0.0.1:27029` FM27 bridge.
pub fn bridge_call(cmd: &str, timeout_ms: Option<u64>) -> Result<String, BridgeClientError> {
    default_client().call(cmd, timeout_ms.unwrap_or(15_000))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader};
    use std::net::TcpListener;
    use std::thread;

    #[test]
    fn validate_cmd_rejects_newlines_and_oversize() {
        assert!(validate_cmd("ping").is_ok());
        assert!(validate_cmd("bad\ncmd").is_err());
        assert!(validate_cmd("bad\rcmd").is_err());
        let huge = "a".repeat(MAX_CMD_LEN + 1);
        assert!(validate_cmd(&huge).is_err());
    }

    #[test]
    fn bridge_client_framing_and_reconnect_on_eof() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();

        let (closed_tx, closed_rx) = std::sync::mpsc::channel();
        let server = thread::spawn(move || {
            // Connection 1: answer 1 request, then close to simulate dropped socket.
            let (mut s1, _) = listener.accept().unwrap();
            let mut r1 = BufReader::new(s1.try_clone().unwrap());
            let mut line = String::new();
            r1.read_line(&mut line).unwrap();
            assert_eq!(line, "PING\n");
            s1.write_all(b"{\"ok\":true,\"pong\":1}\r\n").unwrap();
            drop(r1);
            drop(s1);
            closed_tx.send(()).unwrap();

            // Connection 2: client auto-reconnects seamlessly.
            let (mut s2, _) = listener.accept().unwrap();
            let mut r2 = BufReader::new(s2.try_clone().unwrap());
            let mut line2 = String::new();
            r2.read_line(&mut line2).unwrap();
            assert_eq!(line2, "VERSION\n");
            s2.write_all(b"{\"version\":\"0.4.2\"}\n").unwrap();
        });

        let client = BridgeClient::new(addr);
        let r1 = client.call("PING", 2000).unwrap();
        assert_eq!(r1, r#"{"ok":true,"pong":1}"#);

        // The second call must find s1 already closed and reconnect.
        closed_rx.recv().unwrap();
        let r2 = client.call("VERSION", 2000).unwrap();
        assert_eq!(r2, r#"{"version":"0.4.2"}"#);

        server.join().unwrap();
    }

    #[test]
    fn roundtrip_enforces_total_deadline_on_trickling_server() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();

        let server = thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            let mut r = BufReader::new(s.try_clone().unwrap());
            let mut line = String::new();
            r.read_line(&mut line).unwrap();
            assert_eq!(line, "PING\n");

            // Trickle 1 byte every 35 ms without '\n' for ~1.4s total,
            // shorter than the 150 ms per-call timeout individually,
            // so only a strict total deadline stops it.
            for _ in 0..40 {
                if s.write_all(b"x").is_err() {
                    break;
                }
                thread::sleep(Duration::from_millis(35));
            }
        });

        let mut stream = TcpStream::connect_timeout(&addr, CONNECT_TIMEOUT).unwrap();
        let start = Instant::now();
        let res = BridgeClient::roundtrip(&mut stream, "PING", 150);
        let elapsed = start.elapsed();
        drop(stream);

        assert!(matches!(res, Err(RoundtripErr::Timeout)));
        assert!(
            elapsed < Duration::from_millis(600),
            "roundtrip took {:?}, expected timeout near 150ms",
            elapsed
        );

        server.join().unwrap();
    }

    #[test]
    fn call_never_retries_timed_out_mutating_command() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::sync::Arc;

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let hits = Arc::new(AtomicUsize::new(0));
        let hits_bg = Arc::clone(&hits);

        let server = thread::spawn(move || {
            let (s, _) = listener.accept().unwrap();
            hits_bg.fetch_add(1, Ordering::SeqCst);
            let mut r = BufReader::new(s);
            let mut line = String::new();
            r.read_line(&mut line).unwrap();
            assert!(line.starts_with("SENDJ "));
            // Simulate a slow in-game write that finishes after client timeout.
            thread::sleep(Duration::from_millis(300));
        });

        let client = BridgeClient::new(addr);
        let err = client.call("SENDJ 1 Foo - {}", 120).unwrap_err();
        assert_eq!(err, BridgeClientError::Timeout);
        server.join().unwrap();
        assert_eq!(hits.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn call_never_retries_mutating_command_after_eof() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::sync::Arc;

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let hits = Arc::new(AtomicUsize::new(0));
        let hits_bg = Arc::clone(&hits);

        let server = thread::spawn(move || {
            let (s, _) = listener.accept().unwrap();
            hits_bg.fetch_add(1, Ordering::SeqCst);
            let mut r = BufReader::new(s);
            let mut line = String::new();
            r.read_line(&mut line).unwrap();
            // Drop socket immediately without replying.
        });

        let client = BridgeClient::new(addr);
        let err = client.call("WRITE Foo|-|1 {}", 500).unwrap_err();
        assert_eq!(err, BridgeClientError::Closed);
        server.join().unwrap();
        assert_eq!(hits.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn is_mutating_cmd_classifies_verbs() {
        assert!(is_mutating_cmd("SENDJ 1 Foo - {}"));
        assert!(is_mutating_cmd("write Foo|-|1 {}"));
        assert!(is_mutating_cmd("WRITEUI Foo|-|1 {}"));
        assert!(is_mutating_cmd("SETDATA 1:1 {}"));
        assert!(!is_mutating_cmd("PING"));
        assert!(!is_mutating_cmd("READ Foo|-|1"));
        assert!(!is_mutating_cmd("TREE {}"));
    }
}
