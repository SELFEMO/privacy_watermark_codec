use std::{fs, io::Write, path::Path};

use base64::{engine::general_purpose::STANDARD, Engine};
use chrono::Utc;
use serde::{Deserialize, Serialize};

use crate::{
    crypto::{derive_key, random_bytes, DEFAULT_PBKDF2_ITERATIONS, KEY_LEN, SALT_LEN},
    error::{CoreError, Result},
};
use zeroize::{Zeroize, ZeroizeOnDrop};

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum KeyMode {
    Independent,
    Shared,
    Custom,
}

#[derive(Clone, Zeroize, ZeroizeOnDrop)]
pub struct WatermarkKey {
    #[zeroize(skip)]
    pub mode: KeyMode,
    pub salt: [u8; SALT_LEN],
    pub derived_key: [u8; KEY_LEN],
    pub iterations: u32,
}

#[derive(Debug, Clone)]
pub enum KeySource {
    KeyFile(KeyFile),
    KeyFiles(Vec<KeyFile>),
    CustomPassword(String),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KeyFile {
    pub version: u8,
    pub algorithm: String,
    pub iterations: u32,
    pub salt: String,
    pub derived_key: String,
    pub created_at: String,
    pub mode: KeyMode,
}

impl WatermarkKey {
    pub fn random(mode: KeyMode) -> Self {
        let salt = random_bytes::<SALT_LEN>();
        let secret = random_bytes::<KEY_LEN>();
        let derived_key = derive_key(&secret, &salt, DEFAULT_PBKDF2_ITERATIONS);
        Self {
            mode,
            salt,
            derived_key,
            iterations: DEFAULT_PBKDF2_ITERATIONS,
        }
    }

    pub fn from_password(password: &str, salt: Option<[u8; SALT_LEN]>) -> Result<Self> {
        if password.chars().count() < 12 {
            return Err(CoreError::InvalidArgument(
                "自定义密码至少需要 12 个字符".into(),
            ));
        }
        let salt = salt.unwrap_or_else(random_bytes::<SALT_LEN>);
        let derived_key = derive_key(password.as_bytes(), &salt, DEFAULT_PBKDF2_ITERATIONS);
        Ok(Self {
            mode: KeyMode::Custom,
            salt,
            derived_key,
            iterations: DEFAULT_PBKDF2_ITERATIONS,
        })
    }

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
    pub fn read(path: impl AsRef<Path>) -> Result<Self> {
        let content = fs::read_to_string(path)?;
        let file: Self = serde_json::from_str(&content)
            .map_err(|error| CoreError::InvalidKeyFile(error.to_string()))?;
        file.validate()?;
        Ok(file)
    }

    pub fn write(&self, path: impl AsRef<Path>) -> Result<()> {
        let path = path.as_ref();
        let content = serde_json::to_string_pretty(self)?;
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

    pub fn validate(&self) -> Result<()> {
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
        let _ = self.to_watermark_key()?;
        Ok(())
    }

    pub fn to_watermark_key(&self) -> Result<WatermarkKey> {
        let salt_vec = STANDARD
            .decode(&self.salt)
            .map_err(|error| CoreError::InvalidKeyFile(error.to_string()))?;
        let key_vec = STANDARD
            .decode(&self.derived_key)
            .map_err(|error| CoreError::InvalidKeyFile(error.to_string()))?;

        let salt: [u8; SALT_LEN] = salt_vec
            .try_into()
            .map_err(|_| CoreError::InvalidKeyFile("salt 长度必须为 16 字节".into()))?;
        let derived_key: [u8; KEY_LEN] = key_vec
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

fn restrict_key_file_acl(path: &Path) -> std::io::Result<()> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x08000000;
        let user = std::env::var("USERNAME").map_err(std::io::Error::other)?;
        // 权限设置失败必须中止，不能报告密钥已安全保存。
        // Abort on ACL failure rather than claim the key was safely saved.
        // CREATE_NO_WINDOW 避免编码完成写密钥时弹出命令行窗口一闪而过。
        // CREATE_NO_WINDOW prevents a console window from flashing when the key is written after a successful encode.
        let status = std::process::Command::new("icacls")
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
        // 在子进程中替换用户名，避免并行测试受到进程环境修改的影响。
        // Override the account only in a child process so parallel tests keep their environment.
        use std::os::windows::process::CommandExt;
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .arg("--exact").arg("keyfile::tests::acl_failure_removes_the_unwritten_key")
            .env("PWC_ACL_FAILURE_TEST_CHILD", "1")
            .env("USERNAME", format!("pwc-nonexistent-user-{}", std::process::id()))
            .creation_flags(0x08000000)
            .status().unwrap();
        assert!(status.success());
    }
}
