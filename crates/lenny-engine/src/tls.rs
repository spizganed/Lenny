//! One TLS connection that a reading and a writing thread share.
//!
//! `rustls::StreamOwned` has no split: a lock around its `read` would block
//! the writer. Here `read` waits on the socket without any lock.

use std::io::{self, ErrorKind, Read, Write};
use std::net::{Shutdown, TcpStream};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use lenny_proto::control;
use lenny_proto::message::Message;
use rustls::Connection;
use rustls::crypto::CryptoProvider;

pub const DEAD: Duration = Duration::from_secs(3);

/// A panic in one thread must not take the others down.
pub fn lock<T: ?Sized>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Deprecated only because it has no post-quantum key exchange. The other
/// provider is a large C build.
#[allow(deprecated)]
pub fn provider() -> CryptoProvider {
    rustls::crypto::ring::default_provider()
}

pub struct Conn {
    tcp: TcpStream,
    tls: Mutex<Connection>,
    /// Keeps the records in order on the wire. Always taken before `tls`.
    out: Mutex<()>,
}

impl Conn {
    pub fn new(tcp: TcpStream, tls: impl Into<Connection>) -> io::Result<Self> {
        tcp.set_nodelay(true)?;
        tcp.set_write_timeout(Some(DEAD))?;
        Ok(Self { tcp, tls: Mutex::new(tls.into()), out: Mutex::new(()) })
    }

    pub fn send(&self, message: &Message) -> io::Result<()> {
        self.write(&control::frame(message))
    }

    /// Also sends what TLS itself has to say, so `plain` may be empty.
    pub fn write(&self, mut plain: &[u8]) -> io::Result<()> {
        let _order = lock(&self.out);
        let mut wire = Vec::with_capacity(plain.len() + 512);
        {
            let mut tls = lock(&self.tls);
            loop {
                let n = tls.writer().write(plain)?;
                plain = &plain[n..];
                while tls.wants_write() {
                    tls.write_tls(&mut wire)?;
                }
                if plain.is_empty() {
                    break;
                }
                if n == 0 {
                    return Err(ErrorKind::WriteZero.into());
                }
            }
        }
        // A part of a record may be out: the connection is of no use after an error.
        (&self.tcp).write_all(&wire).inspect_err(|_| self.close())
    }

    /// Waits for bytes and appends what they decrypt to, which may be nothing.
    fn fill(&self, raw: &mut [u8], plain: &mut Vec<u8>) -> io::Result<()> {
        let n = (&self.tcp).read(raw)?;
        if n == 0 {
            return Err(ErrorKind::UnexpectedEof.into());
        }
        let mut wire = &raw[..n];
        let mut tls = lock(&self.tls);
        while !wire.is_empty() {
            if tls.read_tls(&mut wire)? == 0 {
                return Err(ErrorKind::UnexpectedEof.into());
            }
            let state = tls.process_new_packets().map_err(|e| io::Error::new(ErrorKind::InvalidData, e))?;
            let (at, len) = (plain.len(), state.plaintext_bytes_to_read());
            plain.resize(at + len, 0);
            tls.reader().read_exact(&mut plain[at..])?;
        }
        let reply = tls.wants_write();
        drop(tls);
        if reply { self.write(&[]) } else { Ok(()) }
    }

    /// Only a client has to wait for this: `examples/fake_phone.rs`.
    #[allow(dead_code)]
    pub fn handshaking(&self) -> bool {
        lock(&self.tls).is_handshaking()
    }

    pub fn close(&self) {
        let _ = self.tcp.shutdown(Shutdown::Both);
    }

    /// Nothing more to send. The peer still gets what was sent: closing with
    /// unread bytes would reset the connection and lose it.
    pub fn finish(&self) {
        let _ = self.tcp.shutdown(Shutdown::Write);
    }
}

/// The reading side. Only one thread has it.
pub struct Reader {
    pub conn: Arc<Conn>,
    raw: Box<[u8]>,
    plain: Vec<u8>,
    pos: usize,
    /// For everything read until it is changed. A slow peer cannot stretch it.
    pub deadline: Option<Instant>,
}

impl Reader {
    pub fn new(conn: Arc<Conn>, deadline: Instant) -> Self {
        let raw = vec![0; 32 * 1024].into();
        Self { conn, raw, plain: Vec::new(), pos: 0, deadline: Some(deadline) }
    }

    /// The longest silence. `None` waits for ever.
    pub fn patience(&mut self, silence: Option<Duration>) -> io::Result<()> {
        self.deadline = None;
        self.conn.tcp.set_read_timeout(silence)
    }

    /// Waits for `time`, keeps what comes for later. An error: the peer is gone.
    pub fn listen(&mut self, time: Duration) -> io::Result<()> {
        self.patience(Some(time))?;
        if self.plain.len() > 64 * 1024 {
            return Err(ErrorKind::InvalidData.into());
        }
        match self.conn.fill(&mut self.raw, &mut self.plain) {
            Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => Ok(()),
            other => other,
        }
    }
}

impl Read for Reader {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.pos == self.plain.len() {
            self.pos = 0;
            self.plain.clear();
        }
        while self.plain.is_empty() {
            if let Some(deadline) = self.deadline {
                let left = deadline.saturating_duration_since(Instant::now());
                if left.is_zero() {
                    return Err(ErrorKind::TimedOut.into());
                }
                self.conn.tcp.set_read_timeout(Some(left))?;
            }
            self.conn.fill(&mut self.raw, &mut self.plain)?;
        }
        let n = buf.len().min(self.plain.len() - self.pos);
        buf[..n].copy_from_slice(&self.plain[self.pos..self.pos + n]);
        self.pos += n;
        Ok(n)
    }
}

/// One control message. `None`: a type this version does not know.
pub fn read_message(from: &mut impl Read, max: usize) -> io::Result<Option<Message>> {
    let mut len = [0; 4];
    from.read_exact(&mut len)?;
    let len = u32::from_le_bytes(len) as usize;
    if len > max {
        return Err(ErrorKind::InvalidData.into());
    }
    let mut json = vec![0; len];
    from.read_exact(&mut json)?;
    Ok(Message::decode(&json))
}
