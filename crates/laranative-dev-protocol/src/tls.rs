//! The developer pairs by scanning a key, so no CA installation or certificate exceptions
//! are needed. TLS 1.3 authenticates that raw public key (RFC 7250) before any HTTP bytes.
use std::sync::Arc;

use tokio_rustls::rustls::{
    self, ClientConfig, DigitallySignedStruct, Error, SignatureScheme,
    client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier},
    crypto::{aws_lc_rs, verify_tls13_signature_with_raw_key},
    pki_types::{CertificateDer, ServerName, SubjectPublicKeyInfoDer, UnixTime},
};

use crate::ConnectLink;

impl ConnectLink {
    /// Authenticate only the key conveyed by the user's pairing code. A legacy link cannot
    /// prove the server's identity and must never be tried as plaintext.
    pub fn tls_connector(&self) -> Result<tokio_rustls::TlsConnector, String> {
        let Some(key) = self.server_key.as_ref().filter(|_| self.url.scheme() == "https") else {
            return Err("This code predates encrypted previews. Update the LaraNative CLI, restart laranative dev and scan the new code.".into());
        };
        let provider = Arc::new(aws_lc_rs::default_provider());
        let config = ClientConfig::builder_with_provider(provider.clone())
            .with_protocol_versions(&[&rustls::version::TLS13])
            .map_err(|e| e.to_string())?
            .dangerous()
            .with_custom_certificate_verifier(Arc::new(PairedKey { key: key.clone().into(), provider }))
            .with_no_client_auth();
        Ok(Arc::new(config).into())
    }
}

/// For raw public keys the trust anchor is the exact SPKI in the QR code. There is no X.509
/// chain or DNS identity. Only rustls can validate proof of possession in CertificateVerify.
#[derive(Debug)]
struct PairedKey {
    key: SubjectPublicKeyInfoDer<'static>,
    provider: Arc<rustls::crypto::CryptoProvider>,
}

impl ServerCertVerifier for PairedKey {
    fn requires_raw_public_keys(&self) -> bool {
        true
    }

    fn verify_server_cert(
        &self,
        presented: &CertificateDer<'_>,
        intermediates: &[CertificateDer<'_>],
        _: &ServerName<'_>,
        _: &[u8],
        _: UnixTime,
    ) -> Result<ServerCertVerified, Error> {
        if !intermediates.is_empty() || presented.as_ref() != self.key.as_ref() {
            return Err(Error::InvalidCertificate(rustls::CertificateError::UnknownIssuer));
        }
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        _: &CertificateDer<'_>,
        signature: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        verify_tls13_signature_with_raw_key(
            message,
            &self.key,
            signature,
            &self.provider.signature_verification_algorithms,
        )
    }

    fn verify_tls12_signature(
        &self,
        _: &[u8],
        _: &CertificateDer<'_>,
        _: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        Err(Error::General("TLS 1.3 required".into()))
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        vec![SignatureScheme::ED25519]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_links_cannot_open_a_transport() {
        for url in ["http://192.168.0.1:8000", "http://127.0.0.1:8000", "https://dev.test"] {
            let link = ConnectLink::new(url.parse().unwrap(), "secret");
            assert!(link.tls_connector().is_err());
            assert!(link.over_usb().tls_connector().is_err());
        }
    }

    #[test]
    fn pairing_survives_scanning_and_usb_and_approvals_are_bound_to_the_key() {
        let link = ConnectLink::new("https://192.168.1.2:8000".parse().unwrap(), "secret")
            .with_server_key(&[1; 44])
            .with_entry("/notes?preview=1")
            .unwrap();
        for raw in [link.to_string(), link.web()] {
            let parsed = ConnectLink::parse(&raw).unwrap();
            assert_eq!(parsed, link);
            assert!(parsed.tls_connector().is_ok());
            assert!(ConnectLink::parse(&raw.replace("https://192.", "http://192.")).is_err());
        }
        assert_ne!(link.fingerprint(), link.clone().with_server_key(&[2; 44]).fingerprint());
        assert_eq!(link.over_usb().preview_url(), link.preview_url());
        assert_eq!(link.over_usb().url.scheme(), "https");
        assert_eq!(link.preview_url().host_str(), Some("127.0.0.1"));
    }
}
