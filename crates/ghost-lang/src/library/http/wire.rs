//! A connection, in the open or not, of which one thread can read while another writes.

use std::fs::File;
use std::io::{self, ErrorKind, Read, Write};
use std::net::{Shutdown, TcpStream};
#[cfg(feature = "https")]
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, TryLockError};

pub(super) struct Wire {
    socket: TcpStream,
    #[cfg(feature = "https")]
    secret: Option<Arc<Secret>>,
}

/// What both ends know and nobody in between.
#[cfg(feature = "https")]
struct Secret {
    state: Mutex<rustls::Connection>,
    /// Held while something is sent, so that all of it goes out in order. Whoever has it may take
    /// the other, and never the other way round. Whoever reads must never wait for it: the one that
    /// has it may be waiting for the other side, and that one for somebody who reads.
    turn: Mutex<()>,
}

#[cfg(feature = "https")]
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Wire {
    pub fn plain(socket: TcpStream) -> Wire {
        Wire {
            socket,
            #[cfg(feature = "https")]
            secret: None,
        }
    }

    /// Agrees with the other side on how to keep it secret.
    #[cfg(feature = "https")]
    pub fn secret(mut socket: TcpStream, state: impl Into<rustls::Connection>) -> io::Result<Wire> {
        let mut state = state.into();
        while state.is_handshaking() {
            state.complete_io(&mut socket)?;
        }
        let secret = Secret { state: Mutex::new(state), turn: Mutex::new(()) };
        Ok(Wire { socket, secret: Some(Arc::new(secret)) })
    }

    pub fn socket(&self) -> &TcpStream {
        &self.socket
    }

    /// Sends some bytes of a file, and answers how many there were.
    pub fn send_file(&mut self, file: &mut File, length: u64) -> io::Result<u64> {
        let mut file = Read::by_ref(file).take(length);
        #[cfg(feature = "https")]
        if self.secret.is_some() {
            // Each part costs a call to the system or two.
            return io::copy(&mut io::BufReader::with_capacity(1 << 16, file), self);
        }
        // Here the system does it by itself.
        io::copy(&mut file, &mut self.socket)
    }

    /// Says that nothing more is going to be sent.
    pub fn finish(&mut self) -> io::Result<()> {
        #[cfg(feature = "https")]
        if let Some(secret) = &self.secret {
            let _turn = lock(&secret.turn);
            lock(&secret.state).send_close_notify();
            secret.send(&self.socket)?;
        }
        self.socket.shutdown(Shutdown::Write)
    }

    /// Whether the other side has hung up. It may have asked for more, which is still to be read.
    pub fn has_left(&self) -> bool {
        if self.socket.set_nonblocking(true).is_err() {
            return true;
        }
        let is_open = self.is_open();
        self.socket.set_nonblocking(false).is_err() || !is_open
    }

    /// The same for one that doesn't wait.
    fn is_open(&self) -> bool {
        let is_quiet =
            |why: io::Error| matches!(why.kind(), ErrorKind::WouldBlock | ErrorKind::Interrupted);
        #[cfg(feature = "https")]
        if let Some(secret) = &self.secret {
            let mut state = lock(&secret.state);
            // What is there may be only its goodbye.
            return loop {
                match state.read_tls(&mut &self.socket) {
                    Ok(0) => break false,
                    Ok(_) => match state.process_new_packets() {
                        Ok(found) if found.peer_has_closed() => break false,
                        Ok(_) => {}
                        Err(_) => break false,
                    },
                    // It has sent more than is kept.
                    Err(why) if why.kind() == ErrorKind::Other => break true,
                    Err(why) => break is_quiet(why),
                }
            };
        }
        self.socket.peek(&mut [0]).map_or_else(is_quiet, |count| count > 0)
    }

    /// The same connection once more, for another thread.
    pub fn try_clone(&self) -> io::Result<Wire> {
        Ok(Wire {
            socket: self.socket.try_clone()?,
            #[cfg(feature = "https")]
            secret: self.secret.clone(),
        })
    }
}

#[cfg(feature = "https")]
impl Secret {
    /// Sends what is ready to be sent, by whoever has the turn.
    fn send(&self, mut socket: &TcpStream) -> io::Result<()> {
        loop {
            let mut bytes = Vec::new();
            let mut state = lock(&self.state);
            while state.wants_write() {
                state.write_tls(&mut bytes)?;
            }
            // Whoever reads goes on while this is on its way.
            drop(state);
            if bytes.is_empty() {
                return Ok(());
            }
            socket.write_all(&bytes)?;
        }
    }

    /// Sends an answer of the protocol itself, such as to a new key. If it is not the turn of this
    /// thread, the one that has it does so.
    fn answer(&self, socket: &TcpStream) -> io::Result<()> {
        while lock(&self.state).wants_write() {
            let _turn = match self.turn.try_lock() {
                Ok(turn) => turn,
                Err(TryLockError::Poisoned(turn)) => turn.into_inner(),
                Err(TryLockError::WouldBlock) => break,
            };
            self.send(socket)?;
        }
        Ok(())
    }

    fn read(&self, mut socket: &TcpStream, into: &mut [u8]) -> io::Result<usize> {
        loop {
            let mut state = lock(&self.state);
            match state.reader().read(into) {
                Err(why) if why.kind() == io::ErrorKind::WouldBlock => {}
                found => return found,
            }
            drop(state);
            self.answer(socket)?;
            // Waits without keeping others from writing.
            socket.peek(&mut [0])?;
            let mut state = lock(&self.state);
            state.read_tls(&mut socket)?;
            if let Err(why) = state.process_new_packets() {
                drop(state);
                // The other side is told what is wrong with it.
                let _ = self.answer(socket);
                return Err(io::Error::new(io::ErrorKind::InvalidData, why));
            }
        }
    }

    fn write(&self, socket: &TcpStream, bytes: &[u8]) -> io::Result<usize> {
        let turn = lock(&self.turn);
        let count = lock(&self.state).writer().write(bytes)?;
        self.send(socket)?;
        drop(turn);
        // Whoever reads may have left an answer here a moment ago.
        self.answer(socket)?;
        Ok(count)
    }
}

impl Read for Wire {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        #[cfg(feature = "https")]
        if let Some(secret) = &self.secret {
            return secret.read(&self.socket, into);
        }
        self.socket.read(into)
    }
}

impl Write for Wire {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        #[cfg(feature = "https")]
        if let Some(secret) = &self.secret {
            return secret.write(&self.socket, bytes);
        }
        self.socket.write(bytes)
    }

    fn flush(&mut self) -> io::Result<()> {
        // Everything is sent at once.
        Ok(())
    }
}
