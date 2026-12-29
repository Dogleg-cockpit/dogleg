//! What happens on a connection before a page is asked for: the encryption,
//! which version of HTTP an old browser is given, and a visit without https.
use axum::{
    body::{Body, BodyDataStream, Bytes},
    extract::{ConnectInfo, Request},
    http::header,
    middleware::Next,
    response::Response,
};
use rustls::{CipherSuite, ServerConfig, server::Acceptor};
use std::{
    fs::{File, OpenOptions},
    future::Future,
    io::{Error, ErrorKind, Result, Write},
    net::SocketAddr,
    pin::Pin,
    sync::{Arc, LazyLock, Mutex},
    task::{Context, Poll},
    time::{Duration, Instant},
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
};
use tokio_rustls::{LazyConfigAcceptor, server::TlsStream};
use tokio_stream::Stream;

const PATIENCE: Duration = Duration::from_secs(10);

/// Takes the connections of the home network.
#[derive(Clone)]
pub struct Door {
    current: Arc<ServerConfig>,
    old: Arc<ServerConfig>,
    host: Arc<str>,
}
impl Door {
    pub fn new(cert: Vec<u8>, key: Vec<u8>, host: String) -> anyhow::Result<Self> {
        let key = rustls::pki_types::PrivateKeyDer::try_from(key).map_err(|e| anyhow::anyhow!(e))?;
        #[allow(deprecated)]
        let mut current = ServerConfig::builder()
            .with_no_client_auth()
            .with_single_cert(vec![cert.into()], key)?;
        let mut old = current.clone();
        current.alpn_protocols = vec![b"h2".to_vec(), b"http/1.1".to_vec()];
        old.alpn_protocols = vec![b"http/1.1".to_vec()];
        Ok(Self { current: current.into(), old: old.into(), host: host.into() })
    }
}
/// Answers a plain request with the address of the encrypted page.
async fn send_on(stream: &mut TcpStream, host: &str) -> Result<()> {
    // What was asked is read, or closing would take the answer back.
    // Only the page's own address is named, whatever was asked.
    let _ = stream.read(&mut [0; 4096]).await?;
    let to = format!(
        "HTTP/1.1 307 Temporary Redirect\r\nLocation: https://{host}/\r\nCache-Control: no-store\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
    );
    stream.write_all(to.as_bytes()).await?;
    stream.shutdown().await
}
/// Who types only the address of the PC, without the port, comes here. Port 80
/// may belong to another program. Then it stays that way, and only the whole
/// address works.
pub async fn short(host: SocketAddr) {
    let Ok(listener) = tokio::net::TcpListener::bind((host.ip(), 80)).await else {
        eprintln!("Port 80 is taken, so displays need the whole address with its port.");
        return;
    };
    let few = Arc::new(tokio::sync::Semaphore::new(32));
    loop {
        let Ok((mut stream, peer)) = listener.accept().await else {
            tokio::time::sleep(Duration::from_secs(1)).await;
            continue;
        };
        let home = matches!(peer.ip(), std::net::IpAddr::V4(ip) if ip.is_private() || ip.is_loopback());
        let Ok(place) = few.clone().try_acquire_owned() else { continue };
        if home {
            tokio::spawn(async move {
                let _ = tokio::time::timeout(PATIENCE, send_on(&mut stream, &host.to_string())).await;
                drop(place);
            });
        }
    }
}
impl<S: Send + 'static> axum_server::accept::Accept<TcpStream, S> for Door {
    type Stream = TlsStream<TcpStream>;
    type Service = S;
    type Future = Pin<Box<dyn Future<Output = Result<(Self::Stream, S)>> + Send>>;
    fn accept(&self, stream: TcpStream, service: S) -> Self::Future {
        let door = self.clone();
        Box::pin(async move {
            let greeted = tokio::time::timeout(PATIENCE, door.greet(stream)).await;
            Ok((greeted.map_err(|_| Error::from(ErrorKind::TimedOut))??, service))
        })
    }
}
impl Door {
    async fn greet(&self, mut stream: TcpStream) -> Result<TlsStream<TcpStream>> {
        // Small answers go out at once and do not wait for the last one's receipt.
        stream.set_nodelay(true)?;
        let mut first = [0];
        // An encrypted connection starts with byte 22, a plain request with a letter.
        if stream.peek(&mut first).await? == 1 && first[0].is_ascii_uppercase() {
            send_on(&mut stream, &self.host).await?;
            return Err(Error::new(ErrorKind::InvalidData, "asked without https"));
        }
        let peer = stream.peer_addr()?;
        let hello = LazyConfigAcceptor::new(Acceptor::default(), stream).await?;
        // A browser without TLS 1.3 is from before 2019. Its HTTP/2 was among
        // the first, so it gets the one it has always known.
        let old = !hello.client_hello().cipher_suites().iter().any(|c| {
            matches!(
                c,
                CipherSuite::TLS13_AES_128_GCM_SHA256
                    | CipherSuite::TLS13_AES_256_GCM_SHA384
                    | CipherSuite::TLS13_CHACHA20_POLY1305_SHA256
            )
        });
        let secured = hello.into_stream(if old { &self.old } else { &self.current }.clone()).await;
        note(&peer, || match &secured {
            Ok(_) => format!("connected, {}", if old { "old browser" } else { "current browser" }),
            Err(why) => format!("not connected: {why}"),
        });
        secured
    }
}

/// Which files a display asked for and got, for a page that does not load.
/// Written only while the file is there: make an empty one to turn it on, and
/// restart. It holds no code, no cookie and nothing of the game.
static TRACE: LazyLock<Option<(Mutex<File>, Instant)>> = LazyLock::new(|| {
    let file = OpenOptions::new().append(true).open(".local/page-trace.txt").ok()?;
    // One evening of it is enough.
    (file.metadata().ok()?.len() < 5_000_000).then(|| (Mutex::new(file), Instant::now()))
});
fn note(peer: &SocketAddr, text: impl FnOnce() -> String) {
    if let Some((file, start)) = &*TRACE {
        let line = format!("{:9.3} {peer} {}\n", start.elapsed().as_secs_f64(), text());
        let _ = file.lock().unwrap().write_all(line.as_bytes());
    }
}
/// An answer on its way. Says at its end whether all of it was taken.
struct Sent {
    data: BodyDataStream,
    peer: SocketAddr,
    path: String,
    bytes: usize,
    /// What the answer says it holds. After that much nobody asks for more.
    size: Option<usize>,
    done: bool,
}
impl Stream for Sent {
    type Item = std::result::Result<Bytes, axum::Error>;
    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        let next = Pin::new(&mut self.data).poll_next(cx);
        match &next {
            Poll::Ready(Some(Ok(part))) => self.bytes += part.len(),
            Poll::Ready(None) => self.done = true,
            _ => {}
        }
        next
    }
}
impl Drop for Sent {
    fn drop(&mut self) {
        let how = if self.done || self.size == Some(self.bytes) { "sent" } else { "STOPPED after" };
        note(&self.peer, || format!("{} {how} {} bytes", self.path, self.bytes));
    }
}
pub async fn trace(req: Request, next: Next) -> Response {
    let peer = req.extensions().get::<ConnectInfo<SocketAddr>>().map(|c| c.0);
    let (Some(peer), true) = (peer, TRACE.is_some()) else {
        return next.run(req).await;
    };
    let path = req.uri().path().to_owned();
    let agent = req.headers().get(header::USER_AGENT).cloned();
    note(&peer, || {
        let page = path == "/" || path.ends_with(".html");
        let who = agent.filter(|_| page).map(|a| format!(" {a:?}")).unwrap_or_default();
        format!("{path} asked, {:?}{who}", req.version())
    });
    let res = next.run(req).await;
    note(&peer, || format!("{path} answer {}", res.status().as_u16()));
    let (head, body) = res.into_parts();
    let size = head.headers.get(header::CONTENT_LENGTH).and_then(|v| v.to_str().ok()?.parse().ok());
    let sent = Sent { data: body.into_data_stream(), peer, path, bytes: 0, size, done: false };
    Response::from_parts(head, Body::from_stream(sent))
}
