//! SHA-256 and the hardware RNG. Port of `crypto/*`.

use embassy_stm32::rng::Rng;
use sha2::{Digest, Sha256};

use crate::shared::Shared;

pub fn sha256(data: &[u8]) -> [u8; 32] {
    Sha256::digest(data).into()
}

pub static RNG: Shared<Rng<'static, embassy_stm32::peripherals::RNG>> = Shared::uninit();

/// Fill `buf` with random bytes from the hardware RNG. C: `CRYPT_generate_random_bytes()`.
pub fn random_bytes(buf: &mut [u8]) -> bool {
    RNG.try_with(|r| r.fill_bytes(buf)).is_some()
}
