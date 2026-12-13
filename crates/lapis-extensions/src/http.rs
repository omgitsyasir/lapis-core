//! The one real [`Transport`]: ureq over rustls with ring. It only performs a request; what
//! may be requested is decided in `github.rs`.

use std::io::{self, Read};
use std::sync::Arc;
use std::time::Duration;

use ureq::Agent;
use ureq::tls::TlsConfig;

use crate::github::{Request, Response, Transport};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(30);
const RESPONSE_TIMEOUT: Duration = Duration::from_secs(60);
/// How long a download may stay silent. Every byte received starts it over, so it puts no
/// limit on how long a large download takes.
const IDLE_TIMEOUT: Duration = Duration::from_secs(60);

#[derive(Debug)]
pub(crate) struct Ureq(Agent);

impl Ureq {
    pub fn new() -> Self {
        Self::with_idle_timeout(IDLE_TIMEOUT)
    }

    fn with_idle_timeout(idle: Duration) -> Self {
        // Built with no provider of its own, ureq panics without one. rustls prefers aws-lc-rs
        // for its post-quantum exchange, which needs a C toolchain to build.
        #[allow(deprecated)]
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let tls = TlsConfig::builder()
            .unversioned_rustls_crypto_provider(provider)
            .build();
        let config = Agent::config_builder()
            .tls_config(tls)
            .max_redirects(0)
            .http_status_as_error(false)
            .timeout_connect(Some(CONNECT_TIMEOUT))
            .timeout_recv_response(Some(RESPONSE_TIMEOUT))
            .timeout_per_read(Some(idle))
            .user_agent("lapis-engine")
            .build();
        Self(config.new_agent())
    }
}

impl Transport for Ureq {
    fn get(&self, request: &Request) -> io::Result<Response> {
        let mut call = self.0.get(&request.url);
        for (name, value) in &request.headers {
            call = call.header(*name, value);
        }
        // ureq's errors can quote the address, so only their kind goes on.
        let response = call.call().map_err(|e| match e {
            ureq::Error::Io(e) => io::Error::from(e.kind()),
            ureq::Error::Timeout(_) => io::Error::from(io::ErrorKind::TimedOut),
            _ => io::Error::from(io::ErrorKind::Other),
        })?;
        let status = response.status().as_u16();
        let headers = response
            .headers()
            .iter()
            .filter_map(|(name, value)| {
                Some((name.as_str().to_owned(), value.to_str().ok()?.to_owned()))
            })
            .collect();
        Ok(Response {
            status,
            headers,
            body: Box::new(Body(response.into_body().into_reader())),
        })
    }
}

/// A body whose errors say only their kind. ureq hands a timeout on as `Other`.
struct Body<R>(R);

impl<R: Read> Read for Body<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.0.read(buf).map_err(|error| {
            let cause = error
                .get_ref()
                .and_then(|e| e.downcast_ref::<ureq::Error>());
            io::Error::from(match cause {
                Some(ureq::Error::Timeout(_)) => io::ErrorKind::TimedOut,
                _ => error.kind(),
            })
        })
    }
}

#[cfg(test)]
#[path = "http_tests.rs"]
mod tests;
