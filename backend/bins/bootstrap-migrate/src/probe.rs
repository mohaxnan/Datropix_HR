//! SCRAM-only pre-check (`require_auth=scram-sha-256` semantics, issue 2026-12-09_0300 §2).
//!
//! sqlx answers whatever the server asks for (trust, cleartext, md5, SCRAM) and has no `require_auth`.
//! So before sqlx logs in, this opens its own connection to the same host/port — TLS `verify-full` against
//! the baked RDS bundle ONLY (no public roots) — sends the startup message for the same user/database and
//! reads the server's first authentication request. Unless that request is SASL offering SCRAM-SHA-256, the
//! step fails and sqlx never connects, so no password (cleartext or md5) is ever sent. The probe itself
//! never sends a password: it closes the connection right after reading the request.
//!
//! Residual (documented for review): the check and the real login are two connections. Both use
//! `verify-full` to the same host name, so swapping the server in between needs a valid certificate for
//! that name; sqlx's own TLS additionally trusts the public webpki roots (crate feature), which for an RDS
//! name (`*.rds.amazonaws.com`) are only usable by AWS.

use std::fmt;
use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, ServerName};
use rustls::{ClientConfig, ClientConnection, RootCertStore, StreamOwned};

const TIMEOUT: Duration = Duration::from_secs(15);
const SSL_REQUEST_CODE: i32 = 80_877_103;
const PROTOCOL_3_0: i32 = 196_608;
/// Upper bound for the one message read (an auth request or an error is far smaller).
const MAX_MESSAGE: usize = 64 * 1024;

#[derive(Debug, PartialEq, Eq)]
pub enum ProbeError {
    /// The CA bundle cannot be read or holds no certificate.
    CaBundle,
    Connect,
    /// The server refused TLS (answered something other than `S` to SSLRequest).
    NoTls,
    /// TLS handshake failed (unknown CA, wrong host name, ...).
    Tls,
    /// The server asks for something other than SCRAM-SHA-256 (trust, cleartext, md5, ...).
    NotScram,
    /// The server answered with an ErrorResponse; the SQLSTATE if it had one.
    Server(Option<String>),
    Protocol,
}

impl fmt::Display for ProbeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ProbeError::CaBundle => f.write_str("CA bundle unreadable or empty"),
            ProbeError::Connect => f.write_str("cannot connect"),
            ProbeError::NoTls => f.write_str("server refused TLS"),
            ProbeError::Tls => f.write_str("TLS verify-full failed"),
            ProbeError::NotScram => f.write_str("server does not require SCRAM-SHA-256; refused"),
            ProbeError::Server(Some(code)) => write!(f, "server error sqlstate={code}"),
            ProbeError::Server(None) => f.write_str("server error"),
            ProbeError::Protocol => f.write_str("unexpected server reply"),
        }
    }
}

/// Root store with ONLY the certificates of `path` (the baked RDS bundle).
pub fn load_roots(path: &Path) -> Result<Arc<RootCertStore>, ProbeError> {
    let mut store = RootCertStore::empty();
    for cert in CertificateDer::pem_file_iter(path).map_err(|_| ProbeError::CaBundle)? {
        store
            .add(cert.map_err(|_| ProbeError::CaBundle)?)
            .map_err(|_| ProbeError::CaBundle)?;
    }
    if store.is_empty() {
        return Err(ProbeError::CaBundle);
    }
    Ok(Arc::new(store))
}

/// Ok if the server's first authentication request for `user`@`database` is SCRAM-SHA-256.
pub fn require_scram(
    roots: Arc<RootCertStore>,
    host: &str,
    port: u16,
    user: &str,
    database: &str,
) -> Result<(), ProbeError> {
    let mut tcp = connect(host, port)?;

    // SSLRequest → 'S', then TLS. Anything else: no downgrade.
    let mut request = Vec::with_capacity(8);
    request.extend_from_slice(&8i32.to_be_bytes());
    request.extend_from_slice(&SSL_REQUEST_CODE.to_be_bytes());
    tcp.write_all(&request).map_err(|_| ProbeError::Connect)?;
    let mut answer = [0u8; 1];
    tcp.read_exact(&mut answer)
        .map_err(|_| ProbeError::Connect)?;
    if answer[0] != b'S' {
        return Err(ProbeError::NoTls);
    }

    // Deprecated since rustls 0.23.48 only for lacking post-quantum key exchange; it is the same ring
    // provider sqlx (feature tls-rustls-ring-webpki) uses for the real login, and this connection carries
    // no secret (no password is sent on it).
    #[allow(deprecated)]
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let config = ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|_| ProbeError::Tls)?
        .with_root_certificates(roots)
        .with_no_client_auth();
    let name = ServerName::try_from(host.to_owned()).map_err(|_| ProbeError::Tls)?;
    let connection = ClientConnection::new(Arc::new(config), name).map_err(|_| ProbeError::Tls)?;
    let mut tls = StreamOwned::new(connection, tcp);
    while tls.conn.is_handshaking() {
        tls.conn
            .complete_io(&mut tls.sock)
            .map_err(|_| ProbeError::Tls)?;
    }

    tls.write_all(&startup_message(user, database))
        .and_then(|()| tls.flush())
        .map_err(|_| ProbeError::Connect)?;

    let mut header = [0u8; 5];
    tls.read_exact(&mut header)
        .map_err(|_| ProbeError::Protocol)?;
    let len = i32::from_be_bytes([header[1], header[2], header[3], header[4]]);
    let body_len = usize::try_from(len)
        .ok()
        .and_then(|l| l.checked_sub(4))
        .filter(|l| *l <= MAX_MESSAGE)
        .ok_or(ProbeError::Protocol)?;
    let mut body = vec![0u8; body_len];
    tls.read_exact(&mut body)
        .map_err(|_| ProbeError::Protocol)?;

    // Close without answering: nothing secret was or will be sent on this connection.
    tls.conn.send_close_notify();
    let _ = tls.conn.complete_io(&mut tls.sock);
    classify(header[0], &body)
}

fn connect(host: &str, port: u16) -> Result<TcpStream, ProbeError> {
    let addrs = (host, port)
        .to_socket_addrs()
        .map_err(|_| ProbeError::Connect)?;
    for addr in addrs {
        if let Ok(stream) = TcpStream::connect_timeout(&addr, TIMEOUT) {
            stream
                .set_read_timeout(Some(TIMEOUT))
                .and_then(|()| stream.set_write_timeout(Some(TIMEOUT)))
                .map_err(|_| ProbeError::Connect)?;
            return Ok(stream);
        }
    }
    Err(ProbeError::Connect)
}

/// StartupMessage (protocol 3.0) with only `user` and `database`.
pub fn startup_message(user: &str, database: &str) -> Vec<u8> {
    let mut body = Vec::new();
    body.extend_from_slice(&PROTOCOL_3_0.to_be_bytes());
    for (key, value) in [("user", user), ("database", database)] {
        body.extend_from_slice(key.as_bytes());
        body.push(0);
        body.extend_from_slice(value.as_bytes());
        body.push(0);
    }
    body.push(0);
    let len = i32::try_from(body.len() + 4).unwrap_or(i32::MAX);
    let mut message = len.to_be_bytes().to_vec();
    message.extend_from_slice(&body);
    message
}

/// Decides on the server's first message: `R` + AuthenticationSASL (10) listing SCRAM-SHA-256 → Ok.
pub fn classify(kind: u8, body: &[u8]) -> Result<(), ProbeError> {
    match kind {
        b'R' => {
            let code = body
                .get(..4)
                .map(|b| i32::from_be_bytes([b[0], b[1], b[2], b[3]]))
                .ok_or(ProbeError::Protocol)?;
            if code != 10 {
                // 0 = trust (no password at all), 3 = cleartext, 5 = md5, others = GSS/SSPI/...
                return Err(ProbeError::NotScram);
            }
            let offers_scram = body[4..]
                .split(|b| *b == 0)
                .any(|m| m == b"SCRAM-SHA-256" || m == b"SCRAM-SHA-256-PLUS");
            if offers_scram {
                Ok(())
            } else {
                Err(ProbeError::NotScram)
            }
        }
        b'E' => {
            // Fields: <type byte><cstring>...; 'C' = SQLSTATE (5 chars). Only the code is kept.
            let code = body
                .split(|b| *b == 0)
                .find_map(|field| field.strip_prefix(b"C"))
                .and_then(|c| std::str::from_utf8(c).ok())
                .filter(|c| c.len() == 5 && c.bytes().all(|b| b.is_ascii_alphanumeric()))
                .map(str::to_owned);
            Err(ProbeError::Server(code))
        }
        _ => Err(ProbeError::Protocol),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn auth(code: i32, rest: &[u8]) -> Vec<u8> {
        let mut body = code.to_be_bytes().to_vec();
        body.extend_from_slice(rest);
        body
    }

    #[test]
    fn only_scram_sasl_passes() {
        assert_eq!(classify(b'R', &auth(10, b"SCRAM-SHA-256\0\0")), Ok(()));
        assert_eq!(
            classify(b'R', &auth(10, b"SCRAM-SHA-256-PLUS\0SCRAM-SHA-256\0\0")),
            Ok(())
        );
        assert_eq!(
            classify(b'R', &auth(10, b"OTHER\0\0")),
            Err(ProbeError::NotScram)
        );
        for code in [0, 2, 3, 5, 7, 9] {
            assert_eq!(
                classify(b'R', &auth(code, b"")),
                Err(ProbeError::NotScram),
                "{code}"
            );
        }
        assert_eq!(classify(b'R', b"\0\0"), Err(ProbeError::Protocol));
        assert_eq!(classify(b'Z', b"I"), Err(ProbeError::Protocol));
    }

    #[test]
    fn error_response_keeps_only_the_sqlstate() {
        let body = b"SFATAL\0VFATAL\0C28000\0Mno pg_hba.conf entry for host secret-host\0\0";
        let error = classify(b'E', body).unwrap_err();
        assert_eq!(error, ProbeError::Server(Some("28000".into())));
        assert!(!error.to_string().contains("secret-host"));
    }

    #[test]
    fn missing_or_certless_bundle_is_refused() {
        // The real RDS bundle is checked in the image: tests/acceptance.sh "image's own bundle".
        assert_eq!(
            load_roots(Path::new("certs/does-not-exist.pem")).err(),
            Some(ProbeError::CaBundle)
        );
        let not_pem = Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml");
        assert_eq!(load_roots(&not_pem).err(), Some(ProbeError::CaBundle));
    }

    #[test]
    fn startup_message_layout() {
        let m = startup_message("app_migrator", "datropix");
        let len = i32::from_be_bytes([m[0], m[1], m[2], m[3]]);
        assert_eq!(usize::try_from(len).unwrap(), m.len());
        assert_eq!(&m[4..8], &PROTOCOL_3_0.to_be_bytes());
        assert_eq!(&m[8..], b"user\0app_migrator\0database\0datropix\0\0");
    }
}
