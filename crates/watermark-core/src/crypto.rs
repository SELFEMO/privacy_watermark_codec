//! 系统随机源 OsRng、口令派生 PBKDF2-HMAC-SHA256 和认证加密 ChaCha20-Poly1305。
//! Uses OsRng for randomness, PBKDF2-HMAC-SHA256 for passwords and ChaCha20-Poly1305 for authenticated encryption.
use chacha20poly1305::{
    aead::{Aead, KeyInit},
    ChaCha20Poly1305, Nonce,
};
use pbkdf2::pbkdf2_hmac;
#[cfg(not(test))]
use rand::rngs::OsRng;
use rand::RngCore;
use sha2::Sha256;
use zeroize::Zeroizing;

use crate::error::{CoreError, Result};

/// 新口令密钥的 PBKDF2 迭代基准。
/// PBKDF2 work factor for new password-derived keys.
pub const DEFAULT_PBKDF2_ITERATIONS: u32 = 210_000;
/// 公开盐占 16 字节。
/// Public salts occupy 16 bytes.
pub const SALT_LEN: usize = 16;
/// 加密密钥固定为 32 字节。
/// Payload keys occupy 32 bytes.
pub const KEY_LEN: usize = 32;
/// 同一密钥下禁止复用 nonce。独立随机取 q 个 96 位值，碰撞概率上界为 q(q−1)/2⁹⁷。
/// Never reuse a nonce with one key. For q independent random 96-bit draws, the collision probability is at most q(q−1)/2⁹⁷.
pub const NONCE_LEN: usize = 12;

/// 生产构建使用系统随机源，单元测试使用线程独立的固定流。
/// Production uses OS randomness. Unit tests use deterministic per-thread streams.
pub fn random_bytes<const N: usize>() -> [u8; N] {
    let mut bytes = [0_u8; N];
    #[cfg(not(test))]
    OsRng.fill_bytes(&mut bytes);
    #[cfg(test)]
    {
        use rand::SeedableRng;
        // 固定每个测试线程的随机流，使失败可复现；此分支不进入生产构建，生产仍使用系统随机数。
        // Fix each test thread's random stream for reproducible failures; this branch is absent from production builds, which retain OS randomness.
        thread_local! {
            static RNG: std::cell::RefCell<rand::rngs::StdRng> =
                std::cell::RefCell::new(rand::rngs::StdRng::seed_from_u64(0x5179a3));
        }
        RNG.with(|rng| rng.borrow_mut().fill_bytes(&mut bytes));
    }
    bytes
}

/// 按盐和正迭代次数派生密钥，调用方先校验外部参数。
/// Derives a key using salt and a positive iteration count. Validate external parameters first.
pub fn derive_key(secret: &[u8], salt: &[u8; SALT_LEN], iterations: u32) -> [u8; KEY_LEN] {
    assert!(iterations > 0, "PBKDF2 iterations must be positive");
    let mut key = Zeroizing::new([0_u8; KEY_LEN]);

    // 使用较高迭代次数提高离线口令猜测成本，同时保持桌面端可接受的交互延迟。
    // A high iteration count raises the cost of offline password guessing while keeping desktop interaction practical.
    pbkdf2_hmac::<Sha256>(secret, salt, iterations, &mut *key);
    *key
}

/// 随机生成新 nonce，返回该值与带标签的密文。
/// Samples a fresh nonce and returns it alongside tagged ciphertext.
pub fn encrypt(plaintext: &[u8], key: &[u8; KEY_LEN]) -> Result<([u8; NONCE_LEN], Vec<u8>)> {
    let nonce = random_bytes::<NONCE_LEN>();
    let cipher = ChaCha20Poly1305::new(key.into());
    let ciphertext = cipher
        .encrypt(Nonce::from_slice(&nonce), plaintext)
        .map_err(|_| CoreError::InvalidArgument("水印载荷加密失败".into()))?;
    Ok((nonce, ciphertext))
}

/// 认证成功后返回明文，缓冲区在释放时清零。
/// Returns authenticated plaintext in a buffer that wipes itself on drop.
pub fn decrypt(
    ciphertext: &[u8],
    nonce: &[u8; NONCE_LEN],
    key: &[u8; KEY_LEN],
) -> Result<Zeroizing<Vec<u8>>> {
    let cipher = ChaCha20Poly1305::new(key.into());
    let plaintext = cipher
        .decrypt(Nonce::from_slice(nonce), ciphertext)
        .map_err(|_| CoreError::DecryptionFailed)?;
    Ok(Zeroizing::new(plaintext))
}
