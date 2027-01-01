//! The server's key. Its public half is in every code, and a phone talks to nothing else.

use std::io::{self, Write as _};
use std::path::Path;
use std::sync::Arc;

use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use tokio_rustls::TlsAcceptor;
use tokio_rustls::rustls::{
    self, ServerConfig, crypto::aws_lc_rs as provider, pki_types::PrivatePkcs8KeyDer,
    server::AlwaysResolvesServerRawPublicKeys, sign::CertifiedKey,
};

pub(crate) struct Identity {
    pkcs8: Vec<u8>,
    spki: Vec<u8>,
}

impl Identity {
    /// The key in `file`, which is made if there isn't one, readable by its owner only.
    pub(crate) fn at(file: &Path) -> io::Result<Self> {
        if !file.try_exists()? {
            let key = aws_lc_rs::signature::Ed25519KeyPair::generate_pkcs8v1(&aws_lc_rs::rand::SystemRandom::new())
                .map_err(|_| io::Error::other("the demo's key couldn't be made"))?;
            // A temporary file is its owner's alone, and an existing key is never replaced...
            let dir = file.parent().filter(|dir| !dir.as_os_str().is_empty()).unwrap_or(Path::new("."));
            let mut new = tempfile::NamedTempFile::new_in(dir)?;
            new.write_all(key.as_ref())?;
            new.as_file().sync_all()?;
            new.persist_noclobber(file).map_err(|error| error.error)?;
        }
        let pkcs8 = std::fs::read(file)?;
        let spki = signing_key(&pkcs8)?
            .public_key()
            .ok_or_else(|| io::Error::other("the demo's key has no public half"))?
            .as_ref()
            .to_vec();
        Ok(Self { pkcs8, spki })
    }

    pub(crate) fn spki(&self) -> &[u8] {
        &self.spki
    }

    /// The public half, as codes carry it.
    pub(crate) fn public_key(&self) -> String {
        URL_SAFE_NO_PAD.encode(&self.spki)
    }

    pub(crate) fn acceptor(&self) -> io::Result<TlsAcceptor> {
        let key = CertifiedKey::new(vec![self.spki.clone().into()], signing_key(&self.pkcs8)?);
        let config = ServerConfig::builder_with_provider(Arc::new(provider::default_provider()))
            .with_protocol_versions(&[&rustls::version::TLS13])
            .map_err(io::Error::other)?
            .with_no_client_auth()
            .with_cert_resolver(Arc::new(AlwaysResolvesServerRawPublicKeys::new(Arc::new(key))));
        Ok(TlsAcceptor::from(Arc::new(config)))
    }
}

fn signing_key(pkcs8: &[u8]) -> io::Result<Arc<dyn rustls::sign::SigningKey>> {
    provider::sign::any_supported_type(&PrivatePkcs8KeyDer::from(pkcs8).into()).map_err(io::Error::other)
}
