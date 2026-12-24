//! TLS for Home Assistant: normal certificate checks first. A home server often has a certificate of
//! its own making; then the certificate's SHA-256 fingerprint must be the one noted when this PC was
//! paired. Only pairing notes one, so the PC's key never goes to a server that was not there then.

use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::client::WebPkiServerVerifier;
use rustls::crypto::CryptoProvider;
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{ClientConfig, DigitallySignedStruct, Error, RootCertStore, SignatureScheme};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

#[derive(Debug, Default)]
pub struct PinState {
    /// Pairing: note an unknown certificate instead of refusing it.
    pub trust_new: bool,
    /// host -> pinned fingerprint (hex)
    pub pinned: HashMap<String, String>,
}

#[derive(Debug)]
pub struct PinVerifier {
    webpki: Arc<WebPkiServerVerifier>,
    provider: Arc<CryptoProvider>,
    pub state: Arc<Mutex<PinState>>,
}

pub const UNKNOWN_CERT: &str = "this certificate was not there when the PC was paired";
pub const CHANGED_CERT: &str = "the certificate is not the one from when the PC was paired";

pub fn fingerprint(cert: &[u8]) -> String {
    hex::encode(Sha256::digest(cert))
}

/// Formats a fingerprint as AB:CD:... for people.
pub fn pretty_fp(fp: &str) -> String {
    // groups of four bytes, so the line can wrap in a narrow window
    let bytes: Vec<String> = fp.as_bytes().chunks(2).map(|c| String::from_utf8_lossy(c).to_uppercase()).collect();
    bytes.chunks(4).map(|g| g.join(":")).collect::<Vec<_>>().join(" ")
}

impl ServerCertVerifier for PinVerifier {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        intermediates: &[CertificateDer<'_>],
        server_name: &ServerName<'_>,
        ocsp: &[u8],
        now: UnixTime,
    ) -> Result<ServerCertVerified, Error> {
        let host = server_name.to_str().to_string();
        let fp = fingerprint(end_entity.as_ref());
        let mut st = self.state.lock().unwrap();
        if self.webpki.verify_server_cert(end_entity, intermediates, server_name, ocsp, now).is_ok() {
            return Ok(ServerCertVerified::assertion());
        }
        match st.pinned.get(&host) {
            Some(p) if p.eq_ignore_ascii_case(&fp) => Ok(ServerCertVerified::assertion()),
            Some(_) => Err(Error::General(format!("{CHANGED_CERT} (now {})", pretty_fp(&fp)))),
            None if !st.trust_new => Err(Error::General(UNKNOWN_CERT.into())),
            None => {
                st.pinned.insert(host, fp);
                Ok(ServerCertVerified::assertion())
            }
        }
    }

    fn verify_tls12_signature(&self, message: &[u8], cert: &CertificateDer<'_>, dss: &DigitallySignedStruct) -> Result<HandshakeSignatureValid, Error> {
        rustls::crypto::verify_tls12_signature(message, cert, dss, &self.provider.signature_verification_algorithms)
    }

    fn verify_tls13_signature(&self, message: &[u8], cert: &CertificateDer<'_>, dss: &DigitallySignedStruct) -> Result<HandshakeSignatureValid, Error> {
        rustls::crypto::verify_tls13_signature(message, cert, dss, &self.provider.signature_verification_algorithms)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.provider.signature_verification_algorithms.supported_schemes()
    }
}

#[allow(deprecated)]
pub fn provider() -> Arc<CryptoProvider> {
    Arc::new(rustls::crypto::ring::default_provider())
}

fn roots() -> Arc<RootCertStore> {
    Arc::new(RootCertStore { roots: webpki_roots::TLS_SERVER_ROOTS.iter().cloned().collect() })
}

/// TLS config for Home Assistant, with pinning.
pub fn pinned_config(state: Arc<Mutex<PinState>>) -> Arc<ClientConfig> {
    let provider = provider();
    let webpki = WebPkiServerVerifier::builder_with_provider(roots(), provider.clone()).build().expect("webpki verifier");
    let verifier = PinVerifier { webpki, provider: provider.clone(), state };
    let cfg = ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .expect("tls versions")
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(verifier))
        .with_no_client_auth();
    Arc::new(cfg)
}

/// Normal web TLS (for the update server).
pub fn web_config() -> ClientConfig {
    ClientConfig::builder_with_provider(provider())
        .with_safe_default_protocol_versions()
        .expect("tls versions")
        .with_root_certificates(roots())
        .with_no_client_auth()
}
