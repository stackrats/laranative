//! Signing an update, which the tooling does, and checking one, which the phone does: Ed25519 over
//! the manifest, whose SHA-256s cover its files. The crypto is what rustls already brings.

use aws_lc_rs::signature::{ED25519, Ed25519KeyPair, KeyPair, UnparsedPublicKey};
use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use serde::{Deserialize, Serialize};

use super::{File, Invalid, Manifest, Phone};

/// What a signature is over, before the manifest, so the key's signature on anything else never
/// passes for an update's.
const CONTEXT: &[u8] = b"laranative-update-v1\n";

impl File {
    /// The file at `path` in the app, holding `contents`.
    pub fn new(path: impl Into<String>, contents: &[u8]) -> Self {
        Self { path: path.into(), sha256: sha256(contents), size: contents.len() as u64 }
    }

    /// Whether `contents` is what the file should hold.
    pub fn holds(&self, contents: &[u8]) -> bool {
        contents.len() as u64 == self.size && sha256(contents) == self.sha256
    }
}

impl Manifest {
    /// Sign it with `key`: what goes on the web server.
    pub fn sign(&self, key: &SigningKey) -> String {
        let manifest = serde_json::to_string(self).unwrap_or_default();
        let signature = BASE64.encode(key.0.sign(&signed_bytes(&manifest)));
        serde_json::to_string(&Signed { manifest, signature }).unwrap_or_default()
    }

    /// Read a signed manifest, `text`, from `phone`'s web server, and its ID: the digest of what
    /// was signed. Everything about it is checked, so what comes back can be installed as it says.
    ///
    /// # Errors
    ///
    /// When it isn't signed with the app's key, is for another app or build, or names a file that
    /// can't be the app's.
    pub fn open(text: &[u8], phone: &Phone) -> Result<(String, Self), Invalid> {
        let signed: Signed = serde_json::from_slice(text).map_err(|error| Invalid::Unreadable(error.to_string()))?;
        let key = BASE64.decode(&phone.key).map_err(|_| Invalid::Key)?;
        let signature = BASE64.decode(&signed.signature).map_err(|_| Invalid::Signature)?;
        UnparsedPublicKey::new(&ED25519, key)
            .verify(&signed_bytes(&signed.manifest), &signature)
            .map_err(|_| Invalid::Signature)?;

        // Signed, so it's the publisher's own; and still held to what an update may be...
        let manifest: Self =
            serde_json::from_str(&signed.manifest).map_err(|error| Invalid::Unreadable(error.to_string()))?;
        if manifest.app != phone.app || manifest.build != phone.build {
            return Err(Invalid::Other { app: manifest.app, build: manifest.build });
        }
        manifest.check()?;
        Ok((sha256(signed.manifest.as_bytes()), manifest))
    }
}

/// A manifest and its signature. The manifest is kept as the text that was signed: writing it
/// again could change it, and it'd no longer match.
#[derive(Serialize, Deserialize)]
struct Signed {
    manifest: String,
    signature: String,
}

fn signed_bytes(manifest: &str) -> Vec<u8> {
    [CONTEXT, manifest.as_bytes()].concat()
}

/// The key that signs an app's updates.
pub struct SigningKey(Ed25519KeyPair);

impl SigningKey {
    /// A new key, and the text to keep it as.
    ///
    /// # Errors
    ///
    /// When the system gives no randomness.
    pub fn generate() -> Result<(Self, String), Invalid> {
        let key = Ed25519KeyPair::generate().map_err(|_| Invalid::Key)?;
        let pkcs8 = key.to_pkcs8().map_err(|_| Invalid::Key)?;
        Ok((Self(key), BASE64.encode(pkcs8.as_ref())))
    }

    /// The key kept as `text`.
    ///
    /// # Errors
    ///
    /// When it isn't one.
    pub fn parse(text: &str) -> Result<Self, Invalid> {
        let pkcs8 = BASE64.decode(text.trim()).map_err(|_| Invalid::Key)?;
        Ed25519KeyPair::from_pkcs8(&pkcs8).map(Self).map_err(|_| Invalid::Key)
    }

    /// Its public half, which the app carries.
    pub fn public(&self) -> String {
        BASE64.encode(self.0.public_key().as_ref())
    }
}

/// Whether `key` is a public key, as [`SigningKey::public`] gives it.
pub fn is_public_key(key: &str) -> bool {
    BASE64.decode(key).is_ok_and(|key| key.len() == 32)
}

/// The SHA-256 of `contents`, in hexadecimal.
pub fn sha256(contents: &[u8]) -> String {
    hex(aws_lc_rs::digest::digest(&aws_lc_rs::digest::SHA256, contents).as_ref())
}

/// `bytes` in hexadecimal, as digests are written here.
pub fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;

    bytes.iter().fold(String::with_capacity(bytes.len() * 2), |mut text, byte| {
        let _ = write!(text, "{byte:02x}");
        text
    })
}

#[cfg(test)]
mod tests {
    use super::super::MAX_FILE_BYTES;
    use super::*;

    fn phone(key: &SigningKey) -> Phone {
        Phone {
            app: "com.example.notes".to_owned(),
            build: 1_002_003,
            url: "https://example.com/updates/".to_owned(),
            key: key.public(),
        }
    }

    fn manifest() -> Manifest {
        Manifest {
            app: "com.example.notes".to_owned(),
            build: 1_002_003,
            created: 1_766_000_000_000,
            built_in: false,
            files: vec![
                File::new("public/build/assets/app-C8F9HNMo.js", b"alert(1)"),
                File::new("resources/views/app.html", b"<html></html>"),
            ],
        }
    }

    #[test]
    fn a_phone_opens_what_its_key_signed_and_nothing_else() {
        let (key, kept) = SigningKey::generate().unwrap();
        let key = SigningKey::parse(&kept).inspect(|again| assert_eq!(again.public(), key.public())).unwrap();
        assert!(is_public_key(&key.public()) && !is_public_key("bm9wZQ=="));
        let signed = manifest().sign(&key);
        let (id, opened) = Manifest::open(signed.as_bytes(), &phone(&key)).unwrap();
        assert_eq!(opened, manifest());
        assert_eq!(id.len(), 64);

        // Changed on the web server, by a byte...
        let changed = signed.replace("app-C8F9HNMo", "app-C8F9HNMp");
        assert_ne!(changed, signed);
        assert_eq!(Manifest::open(changed.as_bytes(), &phone(&key)), Err(Invalid::Signature));
        // ...or signed by someone else...
        let (other, _) = SigningKey::generate().unwrap();
        assert_eq!(Manifest::open(manifest().sign(&other).as_bytes(), &phone(&key)), Err(Invalid::Signature));
        // ...or this app's, for another build, or another app with the same key.
        for (app, build) in [("com.example.notes", 1_002_004), ("com.example.other", 1_002_003)] {
            let elsewhere = Manifest { app: app.to_owned(), build, ..manifest() };
            assert_eq!(
                Manifest::open(elsewhere.sign(&key).as_bytes(), &phone(&key)),
                Err(Invalid::Other { app: app.to_owned(), build })
            );
        }
        assert!(matches!(Manifest::open(b"<html>", &phone(&key)), Err(Invalid::Unreadable(_))));
    }

    #[test]
    fn an_update_keeps_to_the_web_files_views_and_language_files() {
        let with = |path: &str| Manifest { files: vec![File::new(path, b"x")], ..manifest() }.check();
        for path in [
            "public/build/manifest.json",
            "public/build/.vite/manifest.json",
            "resources/views/a/b.html",
            "lang/pt_BR.json",
        ] {
            assert_eq!(with(path), Ok(()), "{path}");
        }
        for path in [
            "storage/app.key",
            "public",
            "publicity/a.js",
            "public/../storage/app.key",
            "public//a.js",
            "public/./a.js",
            "public/a\\..\\b",
            "/public/a.js",
            "C:/public/a.js",
            "public/hot",
            "resources/lang/en.json",
            "language/en.json",
        ] {
            assert_eq!(with(path), Err(Invalid::Path(path.to_owned())), "{path}");
        }
        let file = File::new("public/a.js", b"x");
        let twice = Manifest { files: vec![file.clone(), file.clone()], ..manifest() };
        assert_eq!(twice.check(), Err(Invalid::Path("public/a.js".to_owned())));
        let digest = Manifest { files: vec![File { sha256: "../../etc".to_owned(), ..file.clone() }], ..manifest() };
        assert_eq!(digest.check(), Err(Invalid::Path("public/a.js".to_owned())));
        let huge = Manifest { files: vec![File { size: MAX_FILE_BYTES + 1, ..file }], ..manifest() };
        assert_eq!(huge.check(), Err(Invalid::Size("public/a.js".to_owned())));
    }

    #[test]
    fn having_no_files_has_to_be_said() {
        assert_eq!(Manifest { files: vec![], ..manifest() }.check(), Err(Invalid::Empty));
        assert_eq!(Manifest { files: vec![], built_in: true, ..manifest() }.check(), Ok(()));
        assert_eq!(Manifest { built_in: true, ..manifest() }.check(), Err(Invalid::Empty));
    }

    #[test]
    fn files_are_kept_by_what_they_hold() {
        let file = File::new("public/build/assets/app.JS", b"abc");
        assert_eq!(file.sha256, "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        assert_eq!(file.address(), format!("files/{}.js", file.sha256));
        assert_eq!(
            File::new("public/.well-known/apple-app-site-association", b"abc").address(),
            format!("files/{}", file.sha256)
        );
        assert!(file.holds(b"abc") && !file.holds(b"abd") && !file.holds(b"ab"));

        let (key, _) = SigningKey::generate().unwrap();
        assert_eq!(phone(&key).manifest_url(), "https://example.com/updates/1002003.json");
        assert_eq!(phone(&key).file_url(&file), format!("https://example.com/updates/files/{}.js", file.sha256));
    }
}
