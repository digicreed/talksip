//! Connection checks that tell a broken internet connection apart from a
//! calling service that is down.
//!
//! The internet check opens a TCP connection to well-known public
//! resolvers; nothing is sent over it. The service check talks to each
//! account's own server: a SIP `OPTIONS` ping over UDP, or a TCP connection
//! for TCP and TLS accounts. Both report how long the round trip took.

use std::net::{SocketAddr, TcpStream, ToSocketAddrs, UdpSocket};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::Serialize;
use tauri::AppHandle;

use crate::sip::{AccountConfig, Transport};
use crate::storage;

const TIMEOUT: Duration = Duration::from_millis(2000);
/// Independent, widely reachable hosts; any one answering means "online".
const LANDMARKS: [&str; 3] = ["1.1.1.1:443", "8.8.8.8:443", "9.9.9.9:443"];

#[derive(Debug, Serialize)]
pub struct Probe {
    reachable: bool,
    /// Round trip in milliseconds, when reachable.
    ms: Option<u32>,
}

impl From<Option<u32>> for Probe {
    fn from(ms: Option<u32>) -> Self {
        Self {
            reachable: ms.is_some(),
            ms,
        }
    }
}

#[derive(Debug, Serialize)]
pub struct ServiceProbe {
    /// The account's address, as the rest of the app identifies it.
    account: String,
    server: String,
    /// False when the server's name could not be looked up.
    resolved: bool,
    reachable: bool,
    ms: Option<u32>,
}

#[derive(Debug, Serialize)]
pub struct NetStatus {
    internet: Probe,
    services: Vec<ServiceProbe>,
}

fn elapsed_ms(started: Instant) -> u32 {
    u32::try_from(started.elapsed().as_millis()).unwrap_or(u32::MAX)
}

fn tcp_ms(addr: SocketAddr) -> Option<u32> {
    let started = Instant::now();
    TcpStream::connect_timeout(&addr, TIMEOUT).ok()?;
    Some(elapsed_ms(started))
}

/// Time to the first landmark that answers.
fn internet() -> Option<u32> {
    let (tx, rx) = mpsc::channel();
    for landmark in LANDMARKS {
        let tx = tx.clone();
        thread::spawn(move || {
            let _ = tx.send(landmark.parse().ok().and_then(tcp_ms));
        });
    }
    drop(tx);
    rx.iter().flatten().next()
}

/// Splits `host` or `host:port`.
fn split_host(domain: &str, default_port: u16) -> (String, u16) {
    let domain = domain.trim();
    match domain.rsplit_once(':') {
        Some((host, port)) if !host.contains(':') => match port.parse() {
            Ok(port) => (host.to_string(), port),
            Err(_) => (domain.to_string(), default_port),
        },
        _ => (domain.to_string(), default_port),
    }
}

/// Looks a name up without hanging on a dead network.
fn resolve(host: String, port: u16) -> Option<SocketAddr> {
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let found = (host.as_str(), port)
            .to_socket_addrs()
            .ok()
            .and_then(|addrs| {
                let addrs: Vec<_> = addrs.collect();
                addrs
                    .iter()
                    .find(|a| a.is_ipv4())
                    .or(addrs.first())
                    .copied()
            });
        let _ = tx.send(found);
    });
    rx.recv_timeout(TIMEOUT).ok().flatten()
}

fn unique() -> String {
    static COUNTER: AtomicU32 = AtomicU32::new(0);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.subsec_nanos());
    format!("{nanos:08x}{:04x}", COUNTER.fetch_add(1, Ordering::Relaxed))
}

/// Sends a SIP `OPTIONS` and waits for any reply to it; an error reply
/// still proves the server is there.
fn options_ping(addr: SocketAddr, account: &AccountConfig) -> Option<u32> {
    let (user, domain) = (account.username.trim(), account.domain.trim());
    // These go into the packet as they are.
    let plain = |s: &str| {
        !s.is_empty()
            && !s.contains(|c: char| c.is_whitespace() || c.is_control() || "<>\"".contains(c))
    };
    if !plain(user) || !plain(domain) {
        return None;
    }
    let socket = UdpSocket::bind(if addr.is_ipv4() {
        "0.0.0.0:0"
    } else {
        "[::]:0"
    })
    .ok()?;
    socket.connect(addr).ok()?;
    socket.set_read_timeout(Some(TIMEOUT)).ok()?;
    let local = socket.local_addr().ok()?;
    let id = unique();
    // Sent as the account itself, so the server sees a known user.
    let request = format!(
        "OPTIONS sip:{domain} SIP/2.0\r\n\
         Via: SIP/2.0/UDP {local};branch=z9hG4bK{id};rport\r\n\
         Max-Forwards: 70\r\n\
         From: <sip:{user}@{domain}>;tag={id}\r\n\
         To: <sip:{user}@{domain}>\r\n\
         Call-ID: {id}\r\n\
         CSeq: 1 OPTIONS\r\n\
         User-Agent: Talk SIP\r\n\
         Content-Length: 0\r\n\r\n"
    );
    let started = Instant::now();
    socket.send(request.as_bytes()).ok()?;
    let mut buffer = [0u8; 2048];
    while started.elapsed() < TIMEOUT {
        let length = socket.recv(&mut buffer).ok()?;
        let reply = String::from_utf8_lossy(&buffer[..length]);
        if reply.starts_with("SIP/2.0 ") && reply.contains(&id) {
            return Some(elapsed_ms(started));
        }
    }
    None
}

fn service(account: &AccountConfig) -> ServiceProbe {
    let default_port = if account.transport == Transport::Tls {
        5061
    } else {
        5060
    };
    let (host, port) = split_host(&account.domain, default_port);
    let addr = resolve(host.clone(), port);
    let ms = addr.and_then(|addr| match account.transport {
        Transport::Udp => options_ping(addr, account),
        Transport::Tcp | Transport::Tls => tcp_ms(addr),
    });
    ServiceProbe {
        account: account.aor(),
        server: host,
        resolved: addr.is_some(),
        reachable: ms.is_some(),
        ms,
    }
}

/// Checks the internet and every saved account's server, all at once.
#[tauri::command]
pub async fn net_probe(app: AppHandle) -> Result<NetStatus, String> {
    let accounts = storage::load_accounts(&app);
    tauri::async_runtime::spawn_blocking(move || {
        thread::scope(|scope| {
            let online = scope.spawn(internet);
            let services: Vec<_> = accounts
                .iter()
                .map(|account| scope.spawn(move || service(account)))
                .collect();
            NetStatus {
                services: services.into_iter().filter_map(|s| s.join().ok()).collect(),
                internet: online.join().ok().flatten().into(),
            }
        })
    })
    .await
    .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sip::MediaEncryption;
    use std::net::TcpListener;

    fn account(domain: String, transport: Transport) -> AccountConfig {
        AccountConfig {
            display_name: String::new(),
            username: "1001".into(),
            domain,
            password: String::new(),
            transport,
            media_encryption: MediaEncryption::default(),
        }
    }

    #[test]
    fn splits_host_and_port() {
        assert_eq!(
            split_host("pbx.example.com", 5060),
            ("pbx.example.com".into(), 5060)
        );
        assert_eq!(
            split_host(" pbx.example.com:5080 ", 5060),
            ("pbx.example.com".into(), 5080)
        );
        assert_eq!(split_host("10.0.0.1:x", 5061), ("10.0.0.1:x".into(), 5061));
    }

    #[test]
    fn udp_server_that_answers_is_reachable() {
        let server = UdpSocket::bind("127.0.0.1:0").unwrap();
        let port = server.local_addr().unwrap().port();
        thread::spawn(move || {
            let mut buffer = [0u8; 2048];
            let (length, from) = server.recv_from(&mut buffer).unwrap();
            let request = String::from_utf8_lossy(&buffer[..length]).into_owned();
            assert!(request.starts_with("OPTIONS sip:127.0.0.1:"));
            assert!(request.contains("From: <sip:1001@127.0.0.1:"));
            let call_id = request.lines().find(|l| l.starts_with("Call-ID:")).unwrap();
            // Even a refusal counts as an answer.
            let reply = format!("SIP/2.0 401 Unauthorized\r\n{call_id}\r\n\r\n");
            server.send_to(reply.as_bytes(), from).unwrap();
        });
        let probe = service(&account(format!("127.0.0.1:{port}"), Transport::Udp));
        assert_eq!(probe.account, format!("1001@127.0.0.1:{port}"));
        assert_eq!(probe.server, "127.0.0.1");
        assert!(probe.resolved && probe.reachable && probe.ms.is_some());
    }

    #[test]
    fn silent_udp_server_is_not_reachable() {
        // Bound but never answers.
        let server = UdpSocket::bind("127.0.0.1:0").unwrap();
        let port = server.local_addr().unwrap().port();
        let probe = service(&account(format!("127.0.0.1:{port}"), Transport::Udp));
        assert!(probe.resolved && !probe.reachable && probe.ms.is_none());
    }

    #[test]
    fn tcp_server_is_reachable_until_it_goes_away() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let target = account(format!("127.0.0.1:{port}"), Transport::Tcp);
        assert!(service(&target).reachable);
        drop(listener);
        assert!(!service(&target).reachable);
    }

    #[test]
    fn unknown_name_is_not_resolved() {
        let probe = service(&account("no-such-host.invalid".into(), Transport::Tcp));
        assert!(!probe.resolved && !probe.reachable);
    }
}
