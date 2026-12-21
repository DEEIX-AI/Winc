use ring::{
    aead,
    rand::{SecureRandom, SystemRandom},
};
use zeroize::Zeroizing;

use crate::Error;

pub(crate) fn random<const N: usize>() -> Result<[u8; N], Error> {
    let mut bytes = [0; N];
    SystemRandom::new()
        .fill(&mut bytes)
        .map_err(|_| Error("Random source unavailable".into()))?;
    Ok(bytes)
}

pub(crate) struct Cipher(aead::LessSafeKey);

impl Cipher {
    pub(crate) fn new(key: &[u8; 32]) -> Result<Self, Error> {
        aead::UnboundKey::new(&aead::AES_256_GCM, key)
            .map(aead::LessSafeKey::new)
            .map(Self)
            .map_err(|_| Error("Invalid encryption key".into()))
    }

    pub(crate) fn seal(&self, aad: &[u8], value: &[u8]) -> Result<Vec<u8>, Error> {
        let nonce = random::<12>()?;
        let mut data = value.to_vec();
        self.0
            .seal_in_place_append_tag(
                aead::Nonce::assume_unique_for_key(nonce),
                aead::Aad::from(aad),
                &mut data,
            )
            .map_err(|_| Error("Encryption failed".into()))?;
        let mut sealed = Vec::with_capacity(nonce.len() + data.len());
        sealed.extend_from_slice(&nonce);
        sealed.extend_from_slice(&data);
        Ok(sealed)
    }

    pub(crate) fn open(&self, aad: &[u8], sealed: &[u8]) -> Result<Zeroizing<Vec<u8>>, Error> {
        let (nonce, ciphertext) = sealed
            .split_at_checked(12)
            .ok_or_else(|| Error("Invalid encrypted record".into()))?;
        let nonce: [u8; 12] = nonce
            .try_into()
            .map_err(|_| Error("Invalid nonce".into()))?;
        let mut data = Zeroizing::new(ciphertext.to_vec());
        self.0
            .open_in_place(
                aead::Nonce::assume_unique_for_key(nonce),
                aead::Aad::from(aad),
                &mut data,
            )
            .map_err(|_| Error("Encrypted record could not be authenticated".into()))?;
        let length = data.len() - aead::AES_256_GCM.tag_len();
        data.truncate(length);
        Ok(data)
    }
}

pub(crate) fn aad(namespace: &str, id: &str, revision: u64) -> Vec<u8> {
    let mut bytes = b"winc-store-record-v1".to_vec();
    for part in [namespace, id] {
        bytes.extend_from_slice(&(part.len() as u64).to_be_bytes());
        bytes.extend_from_slice(part.as_bytes());
    }
    bytes.extend_from_slice(&revision.to_be_bytes());
    bytes
}
