//! 独立和共享模式使用随机密钥，自定义模式从口令派生。JSON 密钥文件受平台权限保护。
//! Independent and shared modes use random keys. Custom mode derives a key from a password. Platform permissions protect JSON key files.
use std::{collections::HashMap, fs, io::{Read, Write}, path::Path};

use base64::{engine::general_purpose::STANDARD, Engine};
use chrono::Utc;
use serde::{Deserialize, Serialize};

use crate::{
    crypto::{derive_key, random_bytes, DEFAULT_PBKDF2_ITERATIONS, KEY_LEN, SALT_LEN},
    error::{CoreError, Result},
};
use zeroize::{Zeroize, ZeroizeOnDrop, Zeroizing};

/// 标记单文件、批次共享或口令来源。
/// Identifies per-file, batch-shared or password-derived credentials.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum KeyMode {
    Independent,
    Shared,
    Custom,
}

/// 运行时盐和密钥字节在释放时清零。
/// Runtime salt and key bytes are wiped on drop.
#[derive(Clone, Zeroize, ZeroizeOnDrop)]
pub struct WatermarkKey {
    #[zeroize(skip)]
    pub mode: KeyMode,
    pub salt: [u8; SALT_LEN],
    pub derived_key: [u8; KEY_LEN],
    pub iterations: u32,
}

/// 解码接受单个或多个密钥文件或口令。调试输出脱敏，释放时清零敏感值。
/// Decoding accepts key files or a password. Debug output redacts secrets and drop wipes them.
#[derive(Clone, Zeroize, ZeroizeOnDrop)]
pub enum KeySource {
    KeyFile(KeyFile),
    KeyFiles(Vec<KeyFile>),
    CustomPassword(String),
}

/// 同一批次借用口令或共享按盐索引的已解码密钥。每个密钥随批次结束自动清零。
/// A batch borrows its password or shares decoded keys by salt. Each key is wiped on drop.
pub struct DecodeKeys<'a> {
    pub(crate) files: HashMap<[u8; SALT_LEN], WatermarkKey>,
    pub(crate) password: Option<&'a str>,
}

impl<'a> DecodeKeys<'a> {
    pub fn from_password(password: &'a str) -> Self {
        Self { files: HashMap::new(), password: Some(password) }
    }
}

impl FromIterator<WatermarkKey> for DecodeKeys<'_> {
    fn from_iter<I: IntoIterator<Item = WatermarkKey>>(keys: I) -> Self {
        let mut files = HashMap::new();
        for key in keys {
            // 同盐时沿用首个文件，与顺序查找一致。
            // Keep the first file for each salt, as in sequential lookup.
            files.entry(key.salt).or_insert(key);
        }
        Self { files, password: None }
    }
}

impl From<WatermarkKey> for DecodeKeys<'_> {
    fn from(key: WatermarkKey) -> Self {
        std::iter::once(key).collect()
    }
}

/// Base64 密钥可直接解密，调试时隐藏，释放时清零。
/// The Base64 key grants decryption access. Debug output hides it and drop wipes it.
#[derive(Clone, Serialize, Deserialize, Zeroize, ZeroizeOnDrop)]
pub struct KeyFile {
    #[zeroize(skip)]
    pub version: u8,
    #[zeroize(skip)]
    pub algorithm: String,
    #[zeroize(skip)]
    pub iterations: u32,
    #[zeroize(skip)]
    pub salt: String,
    pub derived_key: String,
    #[zeroize(skip)]
    pub created_at: String,
    #[zeroize(skip)]
    pub mode: KeyMode,
}

impl std::fmt::Debug for KeySource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::KeyFile(file) => f.debug_tuple("KeyFile").field(file).finish(),
            Self::KeyFiles(files) => f.debug_tuple("KeyFiles").field(files).finish(),
            Self::CustomPassword(_) => f.debug_tuple("CustomPassword").field(&"[REDACTED]").finish(),
        }
    }
}

impl std::fmt::Debug for KeyFile {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("KeyFile")
            .field("version", &self.version)
            .field("mode", &self.mode)
            .field("iterations", &self.iterations)
            .field("derived_key", &"[REDACTED]")
            .finish_non_exhaustive()
    }
}

impl WatermarkKey {
    /// 直接生成随机密钥，迭代数字段仅保留文件格式。
    /// Generates key bytes directly and retains the iteration field for the file format.
    pub fn random(mode: KeyMode) -> Self {
        Self {
            mode,
            salt: random_bytes::<SALT_LEN>(),
            derived_key: random_bytes::<KEY_LEN>(),
            iterations: DEFAULT_PBKDF2_ITERATIONS,
        }
    }

    /// 口令至少含 12 个 Unicode 标量值，解码需原盐。
    /// Requires at least 12 Unicode scalar values and the original salt for decoding.
    pub fn from_password(password: &str, salt: Option<[u8; SALT_LEN]>) -> Result<Self> {
        if password.chars().count() < 12 {
            return Err(CoreError::InvalidArgument(
                "自定义密码至少需要 12 个字符".into(),
            ));
        }
        let salt = salt.unwrap_or_else(random_bytes::<SALT_LEN>);
        Ok(Self {
            mode: KeyMode::Custom,
            salt,
            derived_key: derive_key(password.as_bytes(), &salt, DEFAULT_PBKDF2_ITERATIONS),
            iterations: DEFAULT_PBKDF2_ITERATIONS,
        })
    }

    /// 将盐与密钥编码为第一版字段，不保存原口令。
    /// Encodes the salt and key in version 1 fields without storing the password.
    pub fn to_key_file(&self) -> KeyFile {
        KeyFile {
            version: 1,
            algorithm: "PBKDF2-HMAC-SHA256".into(),
            iterations: self.iterations,
            salt: STANDARD.encode(self.salt),
            derived_key: STANDARD.encode(self.derived_key),
            created_at: Utc::now().to_rfc3339(),
            mode: self.mode,
        }
    }
}

impl KeyFile {
    /// 以 64 KiB 为上限读取并校验 JSON。
    /// Reads and validates JSON with a 64 KiB limit.
    pub fn read(path: impl AsRef<Path>) -> Result<Self> {
        Self::read_validated(path.as_ref()).map(|(file, _)| file)
    }

    /// 直接取出校验时已解码的密钥，避免再次解码同一份 Base64。
    /// Return the key decoded during validation without a second Base64 pass.
    pub fn read_key(path: impl AsRef<Path>) -> Result<WatermarkKey> {
        Self::read_validated(path.as_ref()).map(|(_, key)| key)
    }

    fn read_validated(path: &Path) -> Result<(Self, WatermarkKey)> {
        let mut options = fs::OpenOptions::new();
        options.read(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.custom_flags(libc::O_NONBLOCK);
        }
        let mut content = Zeroizing::new(String::new());
        if options.open(path)?.take(64 * 1024 + 1).read_to_string(&mut content)? > 64 * 1024 {
            return Err(CoreError::InvalidKeyFile("密钥文件过大".into()));
        }
        let file: Self = serde_json::from_str(&content)
            .map_err(|error| CoreError::InvalidKeyFile(error.to_string()))?;
        let key = file.validated_key()?;
        Ok((file, key))
    }

    /// 原子创建新文件，拒绝覆盖已有路径。
    /// Atomically creates a file and refuses to overwrite an existing path.
    pub fn write(&self, path: impl AsRef<Path>) -> Result<()> {
        self.validate()?;
        let path = path.as_ref();
        let content = Zeroizing::new(serde_json::to_string_pretty(self)?);
        let mut options = fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            // 创建时即限制权限，避免密钥短暂暴露。
            // Restrict permissions at creation to avoid exposing the key.
            options.mode(0o600);
        }
        let mut file = options.open(path)?;
        if let Err(error) = restrict_key_file_acl(path).and_then(|_| file.write_all(content.as_bytes())) {
            drop(file);
            let _ = fs::remove_file(path);
            return Err(error.into());
        }
        Ok(())
    }

    /// 要求版本 1、指定算法、至少十万次迭代和有效解码长度。
    /// Requires version 1, the named algorithm, at least 100,000 iterations and valid decoded lengths.
    pub fn validate(&self) -> Result<()> {
        self.validated_key().map(drop)
    }

    fn validated_key(&self) -> Result<WatermarkKey> {
        if self.version != 1 {
            return Err(CoreError::InvalidKeyFile(format!(
                "不支持的版本：{}",
                self.version
            )));
        }
        if self.algorithm != "PBKDF2-HMAC-SHA256" {
            return Err(CoreError::InvalidKeyFile(format!(
                "不支持的算法：{}",
                self.algorithm
            )));
        }
        if self.iterations < 100_000 {
            return Err(CoreError::InvalidKeyFile("PBKDF2 迭代次数过低".into()));
        }
        self.to_watermark_key()
    }

    /// 解码 16 字节盐和 32 字节密钥，版本与算法由文件校验负责。
    /// Decodes a 16-byte salt and 32-byte key. File validation checks version and algorithm.
    pub fn to_watermark_key(&self) -> Result<WatermarkKey> {
        let salt_vec = STANDARD
            .decode(&self.salt)
            .map_err(|error| CoreError::InvalidKeyFile(error.to_string()))?;
        let key_vec = Zeroizing::new(
            STANDARD.decode(&self.derived_key)
                .map_err(|error| CoreError::InvalidKeyFile(error.to_string()))?,
        );

        let salt: [u8; SALT_LEN] = salt_vec
            .try_into()
            .map_err(|_| CoreError::InvalidKeyFile("salt 长度必须为 16 字节".into()))?;
        let derived_key: [u8; KEY_LEN] = key_vec
            .as_slice()
            .try_into()
            .map_err(|_| CoreError::InvalidKeyFile("derived_key 长度必须为 32 字节".into()))?;

        Ok(WatermarkKey {
            mode: self.mode,
            salt,
            derived_key,
            iterations: self.iterations,
        })
    }
}

// Windows 写入前收紧空文件 ACL，保留当前写句柄并限制新打开者。失败时调用方尝试删除文件。
// Windows restricts new opens before writing while retaining the current handle. The caller attempts removal on failure.
fn restrict_key_file_acl(path: &Path) -> std::io::Result<()> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x08000000;
        let system32 = std::path::PathBuf::from(
            std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into()),
        ).join("System32");
        let sid = std::process::Command::new(system32.join("whoami.exe"))
            .args(["/user", "/fo", "csv", "/nh"])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .ok()
            .filter(|output| output.status.success())
            .and_then(|output| {
                let row = String::from_utf8_lossy(&output.stdout);
                let sid = row.trim().rsplit(',').next()?.trim_matches('"');
                sid.starts_with("S-1-").then(|| format!("*{sid}"))
            });
        let user = match sid {
            Some(sid) => sid,
            None => format!(
                r"{}\{}",
                std::env::var("USERDOMAIN").map_err(std::io::Error::other)?,
                std::env::var("USERNAME").map_err(std::io::Error::other)?,
            ),
        };
        // 权限设置失败必须中止，不能报告密钥已安全保存。
        // Abort on ACL failure rather than claim the key was safely saved.
        // CREATE_NO_WINDOW 避免编码完成写密钥时弹出命令行窗口一闪而过。
        // CREATE_NO_WINDOW prevents a console window from flashing when the key is written after a successful encode.
        let status = std::process::Command::new(system32.join("icacls.exe"))
            .arg(path)
            .arg("/inheritance:r")
            .arg("/grant:r")
            .arg(format!("{user}:(R,D)"))
            .creation_flags(CREATE_NO_WINDOW)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()?;
        if !status.success() {
            return Err(std::io::Error::other("无法限制密钥文件权限 / Failed to restrict key file permissions"));
        }
    }
    let _ = path;
    Ok(())
}

impl std::fmt::Debug for WatermarkKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WatermarkKey")
            .field("mode", &self.mode)
            .field("iterations", &self.iterations)
            .field("derived_key", &"[redacted]")
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn from_password_requires_twelve_unicode_scalars() {
        assert!(WatermarkKey::from_password("elevenchars", None).is_err());
        assert!(WatermarkKey::from_password("twelvechars!", None).is_ok());
        assert!(WatermarkKey::from_password("十二个汉字密码测试通过了", None).is_ok());
    }

    #[test]
    fn write_keeps_the_key_file_after_acl_restriction() {
        let dir = std::env::temp_dir().join(format!("pwc-keyfile-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("test.key");
        WatermarkKey::random(KeyMode::Independent)
            .to_key_file()
            .write(&path)
            .unwrap();
        assert!(path.is_file());
        let loaded = KeyFile::read(&path).unwrap();
        assert_eq!(loaded.mode, KeyMode::Independent);
        let _ = fs::remove_file(&path);
        let _ = fs::remove_dir(&dir);
    }

    #[cfg(windows)]
    #[test]
    fn acl_failure_removes_the_unwritten_key() {
        if std::env::var_os("PWC_ACL_FAILURE_TEST_CHILD").is_some() {
            let path = std::env::temp_dir().join(format!("pwc-acl-failure-{}.key", std::process::id()));
            let result = WatermarkKey::random(KeyMode::Independent).to_key_file().write(&path);
            assert!(result.is_err());
            assert!(!path.exists());
            return;
        }
        // 仅将子进程的 SystemRoot 指向空目录，确保找不到 System32/icacls.exe。
        // Point only the child's SystemRoot at an empty directory so System32/icacls.exe is missing.
        use std::os::windows::process::CommandExt;
        let system_root = tempfile::tempdir().unwrap();
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .arg("--exact").arg("keyfile::tests::acl_failure_removes_the_unwritten_key")
            .env("PWC_ACL_FAILURE_TEST_CHILD", "1")
            .env("SystemRoot", system_root.path())
            .creation_flags(0x08000000)
            .status().unwrap();
        assert!(status.success());
    }
}
