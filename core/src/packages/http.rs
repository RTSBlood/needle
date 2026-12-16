//! The HTTPS transport: the only code of the project that opens a network connection.
//!
//! * HTTPS only, with certificates checked against the Mozilla root list compiled into the app.
//! * Only GitHub is contacted: `github.com`, and the `githubusercontent.com` hosts it redirects
//!   release downloads to. Redirects are followed by hand, so every hop is checked.
//! * No cookies, no proxy taken from the environment, and no header that identifies the user or
//!   the device: the user agent is a constant without a version number.

use std::io::{self, Read};
use std::sync::Arc;
use std::time::Duration;

use ureq::Agent;
use ureq::http::{HeaderMap, Uri, header};
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};

use super::download::{NetError, Piece, Transport};

/// Names the app, never the user, the device or the version.
const USER_AGENT: &str = "needle";
/// Redirects followed for one file; GitHub needs one.
const MAX_REDIRECTS: u8 = 5;
/// A transfer that stays silent this long is given up. What arrived is kept and resumes later.
const STALL_TIMEOUT: Duration = Duration::from_secs(20);
const COPY_BUFFER_BYTES: usize = 64 * 1024;

/// Downloads files from GitHub over HTTPS.
pub struct HttpTransport {
    agent: Agent,
}

impl HttpTransport {
    /// Prepares the transport; nothing is contacted until a file is requested.
    pub fn new() -> Self {
        let tls = TlsConfig::builder()
            .provider(TlsProvider::Rustls)
            .root_certs(RootCerts::WebPki)
            .unversioned_rustls_crypto_provider(Arc::new(crypto_provider()))
            .build();
        let agent = Agent::config_builder()
            .tls_config(tls)
            .https_only(true)
            // The default would read the proxy variables of the environment.
            .proxy(None)
            // Redirects are followed in `get`, one check per hop.
            .max_redirects(0)
            .http_status_as_error(false)
            .user_agent(USER_AGENT)
            // The bytes are stored and verified exactly as published.
            .accept_encoding("identity")
            .timeout_resolve(Some(Duration::from_secs(15)))
            .timeout_connect(Some(Duration::from_secs(20)))
            .timeout_recv_response(Some(Duration::from_secs(30)))
            .timeout_per_read(Some(STALL_TIMEOUT))
            .timeout_per_write(Some(STALL_TIMEOUT))
            .build()
            .new_agent();
        Self { agent }
    }
}

impl Default for HttpTransport {
    fn default() -> Self {
        Self::new()
    }
}

impl Transport for HttpTransport {
    fn get(
        &self,
        url: &str,
        offset: u64,
        sink: &mut dyn FnMut(Piece<'_>) -> bool,
    ) -> Result<(), NetError> {
        let mut address: Uri = url.parse().map_err(|_| NetError::Redirect)?;
        let mut hops = 0;
        let response = loop {
            if !allowed(&address) {
                return Err(NetError::Redirect);
            }
            let mut request = self.agent.get(&address);
            if offset > 0 {
                request = request.header(header::RANGE, format!("bytes={offset}-"));
            }
            let response = request.call().map_err(|error| net_error(error, false))?;
            if !matches!(response.status().as_u16(), 301 | 302 | 303 | 307 | 308) {
                break response;
            }
            hops += 1;
            let target = response.headers().get(header::LOCATION);
            address = target
                .filter(|_| hops <= MAX_REDIRECTS)
                .and_then(|value| value.to_str().ok()?.parse().ok())
                .ok_or(NetError::Redirect)?;
        };

        let resumed = match response.status().as_u16() {
            200 => offset == 0,
            206 if range_start(response.headers()) == Some(offset) => true,
            404 | 410 => return Err(NetError::NotFound),
            status => return Err(NetError::Status(status)),
        };
        if !sink(Piece::Start { resumed }) {
            return Ok(());
        }
        let mut body = response.into_body().into_reader();
        let mut buffer = vec![0; COPY_BUFFER_BYTES];
        loop {
            match body.read(&mut buffer) {
                Ok(0) => return Ok(()),
                Ok(count) => {
                    if !sink(Piece::Data(&buffer[..count])) {
                        return Ok(());
                    }
                }
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                Err(error) => return Err(net_error(error.into(), true)),
            }
        }
    }
}

/// The *ring* provider of rustls: builds with the Android NDK's compiler alone. It is marked
/// deprecated only because it has no post-quantum key exchange.
#[allow(
    deprecated,
    reason = "the replacement needs build tools the NDK does not have"
)]
fn crypto_provider() -> rustls::crypto::CryptoProvider {
    rustls::crypto::ring::default_provider()
}

/// Whether an address may be contacted: GitHub's own hosts, over HTTPS, on the standard port,
/// without credentials.
fn allowed(address: &Uri) -> bool {
    let Some(authority) = address.authority() else {
        return false;
    };
    let host = authority.host().to_ascii_lowercase();
    address.scheme_str() == Some("https")
        && !authority.as_str().contains('@')
        && matches!(authority.port_u16(), None | Some(443))
        && (host == "github.com" || host.ends_with(".githubusercontent.com"))
}

/// First byte of the body according to `Content-Range: bytes <start>-<end>/<total>`.
fn range_start(headers: &HeaderMap) -> Option<u64> {
    let value = headers.get(header::CONTENT_RANGE)?.to_str().ok()?;
    let (start, _) = value.trim().strip_prefix("bytes ")?.split_once('-')?;
    start.trim().parse().ok()
}

/// Sorts a failure into what the user can be told. `receiving` tells whether the body was
/// already arriving.
fn net_error(error: ureq::Error, receiving: bool) -> NetError {
    match error {
        ureq::Error::Timeout(_) | ureq::Error::BodyStalled => NetError::Timeout,
        ureq::Error::HostNotFound | ureq::Error::ConnectionFailed => NetError::Offline,
        ureq::Error::Tls(_) | ureq::Error::Rustls(_) => NetError::Tls,
        ureq::Error::Io(error) if error.kind() == io::ErrorKind::TimedOut => NetError::Timeout,
        _ if receiving => NetError::Interrupted,
        ureq::Error::Io(_) => NetError::Offline,
        _ => NetError::Interrupted,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn is_allowed(address: &str) -> bool {
        address.parse().is_ok_and(|address| allowed(&address))
    }

    #[test]
    fn only_github_over_https_is_contacted() {
        assert!(is_allowed(
            "https://github.com/owner/name/releases/download/tag/file"
        ));
        assert!(is_allowed(
            "https://release-assets.githubusercontent.com/file?signature=1"
        ));
        assert!(is_allowed("https://objects.githubusercontent.com/file"));
        assert!(is_allowed("https://GitHub.com/owner/name"));
        assert!(is_allowed("https://github.com:443/owner/name"));

        assert!(!is_allowed("http://github.com/owner/name"));
        assert!(!is_allowed("https://github.com:8443/owner/name"));
        assert!(!is_allowed("https://api.github.com/owner/name"));
        assert!(!is_allowed("https://github.com.example.org/owner/name"));
        assert!(!is_allowed("https://examplegithubusercontent.com/file"));
        assert!(!is_allowed(
            "https://githubusercontent.com.example.org/file"
        ));
        assert!(!is_allowed("https://user:secret@github.com/owner/name"));
        assert!(!is_allowed("https://github.com@example.org/owner/name"));
        assert!(!is_allowed("ftp://github.com/owner/name"));
        assert!(!is_allowed("/owner/name"));
    }

    #[test]
    fn the_start_of_a_partial_body_is_read_from_its_header() {
        let mut headers = HeaderMap::new();
        assert_eq!(range_start(&headers), None);
        let value = "bytes 100-199/2566310".parse().unwrap();
        headers.insert(header::CONTENT_RANGE, value);
        assert_eq!(range_start(&headers), Some(100));
        let value = "bytes */2566310".parse().unwrap();
        headers.insert(header::CONTENT_RANGE, value);
        assert_eq!(range_start(&headers), None);
    }

    #[test]
    fn failures_are_sorted_for_the_user() {
        let refused = || io::Error::from(io::ErrorKind::ConnectionRefused);
        assert_eq!(
            net_error(ureq::Error::Io(refused()), false),
            NetError::Offline
        );
        assert_eq!(
            net_error(ureq::Error::Io(refused()), true),
            NetError::Interrupted
        );
        assert_eq!(
            net_error(ureq::Error::HostNotFound, false),
            NetError::Offline
        );
        let timed_out = io::Error::from(io::ErrorKind::TimedOut);
        assert_eq!(
            net_error(ureq::Error::Io(timed_out), true),
            NetError::Timeout
        );
    }
}
