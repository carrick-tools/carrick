//! The connection between the two threads: the same `SyncConn` the `--api` executable runs, over a pair of
//! in-memory queues instead of pipes. No frame is encoded; a payload moves from one side to the other.

use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, RecvError, Sender, TryRecvError};
use std::time::{Duration, Instant};

use tsrs_api_transport::protocol::{ProtocolReader, ProtocolWriter};
use tsrs_api_transport::{Id, Message, Response, ResponseError, TransportError};

/// What the session's thread sends the JS thread.
pub enum Out {
    Done(Vec<u8>),
    Failed(String),
    /// The session asks the client (a module lookup); the JS thread answers before it reads on.
    Call(String, Vec<u8>),
}

/// How long a side looks for its message before it sleeps, in microseconds (CARRICK_EMBED_SPIN_US).
pub static SPIN_US: AtomicU32 = AtomicU32::new(20);
/// Time the session's thread spent on requests, in nanoseconds (from a message read to its answer written).
pub static BUSY_NS: AtomicU64 = AtomicU64::new(0);

pub fn recv<T>(rx: &Receiver<T>) -> Result<T, RecvError> {
    let limit = Duration::from_micros(SPIN_US.load(Ordering::Relaxed).into());
    let start = Instant::now();
    loop {
        for _ in 0..32 {
            match rx.try_recv() {
                Ok(v) => return Ok(v),
                Err(TryRecvError::Disconnected) => return Err(RecvError),
                Err(TryRecvError::Empty) => std::hint::spin_loop(),
            }
        }
        if start.elapsed() >= limit {
            return rx.recv();
        }
    }
}

pub struct Reader(pub Receiver<Message>, pub Option<Instant>);

impl ProtocolReader for Reader {
    fn read_message(&mut self) -> Result<Message, TransportError> {
        if let Some(t) = self.1.take() {
            BUSY_NS.fetch_add(t.elapsed().as_nanos() as u64, Ordering::Relaxed);
        }
        let m = recv(&self.0).map_err(|_| TransportError::Eof)?;
        self.1 = Some(Instant::now());
        Ok(m)
    }
}

pub struct Writer(pub Sender<Out>);

impl Writer {
    fn send(&self, m: Out) -> Result<(), TransportError> {
        self.0.send(m).map_err(|_| TransportError::Closed(None))
    }
}

impl ProtocolWriter for Writer {
    fn write_request(&mut self, _id: &Id, method: &str, params: Option<&[u8]>) -> Result<(), TransportError> {
        self.send(Out::Call(method.to_string(), params.unwrap_or(b"null").to_vec()))
    }
    fn write_notification(&mut self, _method: &str, _params: Option<&[u8]>) -> Result<(), TransportError> {
        Ok(())
    }
    fn write_response(&mut self, _id: &Id, result: &Response) -> Result<(), TransportError> {
        let (Response::Json(b) | Response::ValidJson(b) | Response::Binary(b)) = result;
        self.send(Out::Done(b.clone()))
    }
    fn write_error(&mut self, _id: &Id, err: &ResponseError) -> Result<(), TransportError> {
        self.send(Out::Failed(err.message.clone()))
    }
}
