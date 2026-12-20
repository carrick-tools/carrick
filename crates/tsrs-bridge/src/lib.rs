//! Spike: the tsrs `--api` session inside the Node process, for `new API({ transport })`.
//!
//! The session runs on one thread of its own with the stack the executable gives it (512 MiB). The JS thread sends
//! a request and waits; while it waits it answers the session's own questions (a module lookup), which can come
//! from any compiler thread. JS pulls each question and hands back the answer, so nothing here calls into JS.

#[cfg(feature = "mimalloc")]
#[global_allocator]
static GLOBAL: mimalloc_safe::MiMalloc = mimalloc_safe::MiMalloc;

mod implementations;
mod own;
mod transport;

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{Receiver, Sender, channel};

use napi::bindgen_prelude::{Either, Uint8Array};
use napi::{Error, Result};
use napi_derive::napi;
use tsrs_api::adapter::{ClientConnAdapter, SessionHandler};
use tsrs_api::{Session, SessionOptions};
use tsrs_api_transport::{CallbackConfig, CallbackFs, ConnOptions, Id, Message, ResponseError, SyncConn};
use tsrs_vfs::{FS, bundled, osvfs};

use transport::{BUSY_NS, Out, Reader, SPIN_US, Writer, recv};

#[napi]
pub struct Embedded {
    to: Option<Sender<Message>>,
    from: Receiver<Out>,
    call: Option<(String, Vec<u8>)>,
}

/// The session `tsrs --api` opens (tsrs_cli `new_api_session`), with the library folder named by the caller.
fn serve(cwd: String, lib: String, requests: Receiver<Message>, answers: Sender<Out>) {
    let base: Arc<dyn FS> = Arc::new(bundled::wrap_fs(osvfs::fs()));
    let case_sensitive = osvfs::fs().use_case_sensitive_file_names();
    let config = CallbackConfig::parse::<&str>(&[]).expect("no callbacks");
    let files = Arc::new(CallbackFs::new(base, &config, Some(case_sensitive)));
    let fs: Arc<dyn FS> = Arc::<CallbackFs>::clone(&files);
    let mut options = SessionOptions::new(cwd, bundled::default_lib_path_from(Some(lib)), fs, true);
    options.content_mapper_spawner = Some(Arc::new(tsrs_contentmapper::ProcessSpawner));
    let session = Session::new(options);
    let handler = own::Own { stock: SessionHandler(session.clone()), session: session.clone() };
    let conn = SyncConn::new(
        Box::new(Reader(requests, None)),
        Box::new(Writer(answers)),
        Arc::new(handler),
        ConnOptions::default(),
    );
    files.set_connection(conn.caller());
    session.set_connection(Arc::new(ClientConnAdapter(conn.caller())));
    let _ = conn.run();
}

#[napi]
impl Embedded {
    #[napi(constructor)]
    pub fn new(cwd: String, lib: String) -> Result<Embedded> {
        if let Some(us) = std::env::var("CARRICK_EMBED_SPIN_US").ok().and_then(|v| v.parse().ok()) {
            SPIN_US.store(us, Ordering::Relaxed);
        }
        #[cfg(all(target_os = "linux", feature = "mimalloc"))]
        if std::env::var_os("CARRICK_EMBED_THP").is_some() {
            tsrs_core::allocator::init_mimalloc();
        }
        let (to, requests) = channel();
        let (answers, from) = channel();
        std::thread::Builder::new()
            .name("tsrs-session".into())
            .stack_size(512 << 20)
            .spawn(move || serve(cwd, lib, requests, answers))
            .map_err(|e| Error::from_reason(e.to_string()))?;
        Ok(Embedded { to: Some(to), from, call: None })
    }

    fn send(&self, m: Message) -> Result<()> {
        let sent = self.to.as_ref().is_some_and(|t| t.send(m).is_ok());
        if sent { Ok(()) } else { Err(Error::from_reason("the embedded session is closed")) }
    }

    fn wait(&mut self) -> Result<Option<Vec<u8>>> {
        match recv(&self.from) {
            Ok(Out::Done(b)) => Ok(Some(b)),
            Ok(Out::Failed(m)) => Err(Error::from_reason(m)),
            Ok(Out::Call(name, payload)) => {
                self.call = Some((name, payload));
                Ok(None)
            }
            Err(_) => Err(Error::from_reason("the embedded session ended")),
        }
    }

    /// Sends a request. Its answer as text, or `null` when the session asks something first (`take_call`).
    #[napi]
    pub fn request(&mut self, method: String, payload: String) -> Result<Option<String>> {
        self.send(request(method, payload.into_bytes()))?;
        self.next()
    }

    /// `request` with bytes both ways.
    #[napi]
    pub fn request_binary(&mut self, method: String, payload: &[u8]) -> Result<Option<Uint8Array>> {
        self.send(request(method, payload.to_vec()))?;
        self.next_binary()
    }

    #[napi]
    pub fn next(&mut self) -> Result<Option<String>> {
        let text = self.wait()?.map(String::from_utf8).transpose();
        text.map_err(|e| Error::from_reason(e.to_string()))
    }

    #[napi]
    pub fn next_binary(&mut self) -> Result<Option<Uint8Array>> {
        Ok(self.wait()?.map(Uint8Array::from))
    }

    /// What the session asked: `[name, payload]`.
    #[napi]
    pub fn take_call(&mut self) -> Vec<String> {
        let (name, payload) = self.call.take().unwrap_or_default();
        vec![name, String::from_utf8_lossy(&payload).into_owned()]
    }

    /// The client's answer to that question, or why it has none.
    #[napi]
    pub fn answer(&self, name: String, result: Either<String, ()>, error: Option<String>) -> Result<()> {
        let mut m = Message { id: Some(Id::string(name)), ..Message::default() };
        match (result, error) {
            (Either::A(r), None) => m.result = Some(r.into_bytes()),
            (_, e) => m.error = Some(ResponseError::internal(e.unwrap_or_default())),
        }
        self.send(m)
    }

    /// Milliseconds the session's thread was not waiting for a message.
    #[napi]
    pub fn busy_ms(&self) -> f64 {
        BUSY_NS.load(Ordering::Relaxed) as f64 / 1e6
    }

    #[napi]
    pub fn close(&mut self) {
        self.to = None;
    }
}

fn request(method: String, payload: Vec<u8>) -> Message {
    Message { id: Some(Id::string(method.clone())), method, params: Some(payload), ..Message::default() }
}

/// The addon's identity, as the bridge reports it.
#[napi]
pub fn version() -> String {
    format!("{}+tsrs.7.1.0", env!("CARGO_PKG_VERSION"))
}
