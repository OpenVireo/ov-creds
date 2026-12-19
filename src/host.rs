//! The Host: everything the core asks us to do for it. The core never opens a socket or a file,
//! reads the clock or touches the keychain. It calls these five parts instead.

use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use ov_core::host::{
    ByteStream, Clock, Host, HttpRequest, HttpResponse, HttpTransport, Level, LogSink, Method, TransportError,
};
use ov_core::OvError;

use crate::cache::FileCache;
use crate::store::Keychain;

/// The Host `ov-creds` runs on.
pub fn make_host() -> Result<Host, OvError> {
    Ok(Host {
        http: Arc::new(Http::new()?),
        store: Arc::new(Keychain),
        cache: Arc::new(FileCache::in_data_dir()?),
        clock: Arc::new(SystemClock),
        log: Arc::new(StderrLog),
    })
}

// ------------------------------------------------------------------------------------------ HTTP

/// HTTP with reqwest. The core has two rules for a transport: don't follow redirects, and don't
/// keep cookies (reqwest keeps none unless asked).
struct Http {
    client: reqwest::Client,
}

impl Http {
    fn new() -> Result<Self, OvError> {
        let client = reqwest::Client::builder()
            .user_agent(concat!("ov-creds/", env!("CARGO_PKG_VERSION")))
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(Duration::from_secs(10))
            .build()
            .map_err(|e| OvError::internal(format!("can't start the HTTP client: {e}")))?;
        Ok(Http { client })
    }

    fn build(&self, req: HttpRequest) -> reqwest::RequestBuilder {
        let method = match req.method {
            Method::Get => reqwest::Method::GET,
            Method::Head => reqwest::Method::HEAD,
            Method::Post => reqwest::Method::POST,
            Method::Put => reqwest::Method::PUT,
            Method::Patch => reqwest::Method::PATCH,
            Method::Delete => reqwest::Method::DELETE,
        };
        let mut b = self.client.request(method, &req.url);
        for (name, value) in &req.headers {
            b = b.header(name, value);
        }
        if let Some(body) = req.body {
            b = b.body(body);
        }
        b
    }
}

fn transport_error(e: reqwest::Error) -> TransportError {
    if e.is_timeout() {
        TransportError::Timeout
    } else if e.is_connect() {
        TransportError::Offline // the core falls back to the offline cache
    } else {
        TransportError::Other(e.without_url().to_string())
    }
}

#[async_trait::async_trait]
impl HttpTransport for Http {
    async fn send(&self, req: HttpRequest) -> Result<HttpResponse, TransportError> {
        let r = self.build(req).timeout(Duration::from_secs(30)).send().await.map_err(transport_error)?;
        let status = r.status().as_u16();
        let headers = r
            .headers()
            .iter()
            .map(|(k, v)| (k.as_str().to_owned(), String::from_utf8_lossy(v.as_bytes()).into_owned()))
            .collect();
        let body = r.bytes().await.map_err(transport_error)?.to_vec();
        Ok(HttpResponse { status, headers, body })
    }

    /// The live events stream. Nothing here subscribes to it until Part 6, so there is no stream to open.
    async fn open_stream(&self, _req: HttpRequest) -> Result<Box<dyn ByteStream>, TransportError> {
        Err(TransportError::Other("ov-creds doesn't follow live events yet".into()))
    }
}

// --------------------------------------------------------------------------------- clock, logs

struct SystemClock;

impl Clock for SystemClock {
    fn now_unix_ms(&self) -> i64 {
        let since = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
        i64::try_from(since.as_millis()).unwrap_or(i64::MAX)
    }
}

/// Core log lines go to stderr, because git and Docker read our stdout. Warnings and errors by
/// default; `OV_CREDS_LOG=debug` for more. The core never logs secrets.
struct StderrLog;

impl LogSink for StderrLog {
    fn log(&self, level: Level, target: &str, msg: &str) {
        let max = match std::env::var("OV_CREDS_LOG").as_deref() {
            Ok("debug") => Level::Debug,
            Ok("info") => Level::Info,
            _ => Level::Warn,
        };
        if level <= max {
            eprintln!("[{level:?} {target}] {msg}");
        }
    }
}
