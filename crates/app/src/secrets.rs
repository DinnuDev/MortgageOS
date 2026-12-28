//! Provider credentials live outside the application database, sealed per tenant.
//! The database keeps only an opaque reference. Nothing here is ever sent to the screens.
use crate::error::{AppError, Res};
use argon2::Argon2;
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use rand::RngCore;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use zeroize::Zeroizing;

#[derive(Serialize, Deserialize, Default)]
struct File {
    salt: Vec<u8>,
    sealed: BTreeMap<String, (Vec<u8>, Vec<u8>)>,
}

pub struct SecretBroker {
    path: PathBuf,
    file: File,
    cipher: XChaCha20Poly1305,
}

impl SecretBroker {
    pub fn open(path: &Path, passphrase: &str) -> Res<Self> {
        let file = if path.exists() {
            serde_json::from_slice(&std::fs::read(path)?)?
        } else {
            let mut salt = vec![0u8; 16];
            rand::rngs::OsRng.fill_bytes(&mut salt);
            File { salt, sealed: BTreeMap::new() }
        };
        let mut key = Zeroizing::new([0u8; 32]);
        Argon2::default().hash_password_into(passphrase.as_bytes(), &file.salt, key.as_mut()).map_err(|_| AppError::Secret)?;
        let cipher = XChaCha20Poly1305::new_from_slice(key.as_ref()).map_err(|_| AppError::Secret)?;
        let s = Self { path: path.to_path_buf(), file, cipher };
        if !path.exists() {
            s.save()?;
        }
        Ok(s)
    }
    fn save(&self) -> Res<()> {
        let tmp = self.path.with_extension("tmp");
        std::fs::write(&tmp, serde_json::to_vec(&self.file)?)?;
        std::fs::rename(tmp, &self.path)?;
        Ok(())
    }
    /// The tenant and reference are bound into the seal, so a record can't be opened for anyone else.
    pub fn put(&mut self, tenant: &str, reference: &str, value: &str) -> Res<()> {
        let mut nonce = [0u8; 24];
        rand::rngs::OsRng.fill_bytes(&mut nonce);
        let aad = format!("{tenant}\n{reference}");
        let ct = self
            .cipher
            .encrypt(XNonce::from_slice(&nonce), Payload { msg: value.as_bytes(), aad: aad.as_bytes() })
            .map_err(|_| AppError::Secret)?;
        self.file.sealed.insert(reference.into(), (nonce.to_vec(), ct));
        self.save()
    }
    pub fn get(&self, tenant: &str, reference: &str) -> Res<Zeroizing<String>> {
        let (nonce, ct) = self.file.sealed.get(reference).ok_or(AppError::Secret)?;
        let aad = format!("{tenant}\n{reference}");
        let v = self.cipher.decrypt(XNonce::from_slice(nonce), Payload { msg: ct, aad: aad.as_bytes() }).map_err(|_| AppError::Secret)?;
        Ok(Zeroizing::new(String::from_utf8(v).map_err(|_| AppError::Secret)?))
    }
    pub fn delete(&mut self, reference: &str) -> Res<()> {
        self.file.sealed.remove(reference);
        self.save()
    }
    pub fn clear(&mut self) -> Res<()> {
        self.file.sealed.clear();
        self.save()
    }
}
