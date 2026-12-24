//! HTTPS requests (`docs/07` §2: `ureq` with `rustls`), checked against the certificates the
//! system trusts. No cookies, no identifiers: only the version of Ferrum and the system
//! (`docs/10` §4).

use std::io;
use std::sync::Arc;
use std::time::Duration;

use ferrum_app::update::{Reply, Transport, UpdateError, Version};
use ureq::Agent;
use ureq::tls::{RootCerts, TlsConfig};

/// How long a connection and the start of an answer may take, and a whole download. Reason: a
/// download of 10 MB takes 10 minutes at 17 KB/s; a slower one is tried again a day later.
const CONNECT_TIME: Duration = Duration::from_secs(20);
const ANSWER_TIME: Duration = Duration::from_secs(30);
const TOTAL_TIME: Duration = Duration::from_mins(10);

/// Requests over HTTPS.
pub(crate) struct Https {
    agent: Agent,
}

impl Https {
    /// The client of `version`.
    pub(crate) fn new(version: Version) -> Self {
        #[expect(deprecated, reason = "no post-quantum key exchange: what is fetched is public")]
        let crypto = rustls::crypto::ring::default_provider();
        let tls = TlsConfig::builder()
            .root_certs(RootCerts::PlatformVerifier)
            .unversioned_rustls_crypto_provider(Arc::new(crypto))
            .build();
        let system = (std::env::consts::OS, std::env::consts::ARCH);
        let config = Agent::config_builder()
            .https_only(true)
            .max_redirects(0) // `ferrum_app::update` follows them, between known hosts
            .http_status_as_error(false)
            .user_agent(format!("Ferrum/{version} ({}; {})", system.0, system.1))
            .timeout_connect(Some(CONNECT_TIME))
            .timeout_recv_response(Some(ANSWER_TIME))
            .timeout_global(Some(TOTAL_TIME))
            .tls_config(tls)
            .build();
        Self { agent: config.into() }
    }
}

impl Transport for Https {
    fn get(&self, url: &str) -> Result<Reply, UpdateError> {
        let answer = self.agent.get(url).call().map_err(|_| UpdateError::Network)?;
        let location = answer.headers().get("location").and_then(|text| text.to_str().ok());
        let (status, location) = (answer.status().as_u16(), location.map(str::to_owned));
        let body: Box<dyn io::Read> = Box::new(answer.into_body().into_reader());
        Ok(Reply { status, location, body })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Needs the network, so it runs by hand: `cargo test -p ferrum-app --bin ferrum-update --
    /// --ignored`.
    #[test]
    #[ignore = "connects to github.com"]
    fn github_answers_and_redirects() {
        let https = Https::new(Version::current().unwrap());
        assert_eq!(https.get("https://github.com/robots.txt").unwrap().status, 200);
        let latest = https.get("https://github.com/rust-lang/rust/releases/latest").unwrap();
        assert_eq!(latest.status, 302);
        assert!(
            latest.location.unwrap().starts_with("https://github.com/rust-lang/rust/releases/")
        );
    }

    #[test]
    fn plain_http_is_never_used() {
        let https = Https::new(Version::current().unwrap());
        assert!(matches!(https.get("http://github.com/"), Err(UpdateError::Network)));
    }
}
