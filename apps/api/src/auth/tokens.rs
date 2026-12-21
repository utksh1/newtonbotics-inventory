use rand::{RngCore, rngs::OsRng};
use sha2::{Digest, Sha256};

pub fn generate_opaque_token() -> (String, String) {
    let mut random = [0_u8; 32];
    OsRng.fill_bytes(&mut random);
    let raw = hex::encode(random);
    let hash = Sha256::digest(raw.as_bytes());
    (raw, hex::encode(hash))
}

pub fn hash_token(raw: &str) -> String {
    hex::encode(Sha256::digest(raw.as_bytes()))
}
