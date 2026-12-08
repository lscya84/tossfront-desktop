//! 개인키 보관 / Private key storage.
//!
//! Windows: 자격 증명 관리자(DPAPI로 보호). 그 외: 권한 0600 파일(개발·테스트용).
//! Windows: Credential Manager (DPAPI-protected). Elsewhere: 0600 file (dev/tests).
use std::path::PathBuf;

use anyhow::Result;
use toss_proto::tls::Identity;

pub trait SecretStore: Send + Sync {
    fn load(&self) -> Result<Option<Identity>>;
    fn save(&self, id: &Identity) -> Result<()>;
    fn clear(&self) -> Result<()>;
}

/// 저장된 키를 쓰고, 없으면 만든다 / Load the stored identity or create one.
pub fn load_or_create(store: &dyn SecretStore) -> Result<Identity> {
    if let Some(id) = store.load()? {
        return Ok(id);
    }
    let id = Identity::generate()?;
    store.save(&id)?;
    Ok(id)
}

pub fn default_store(config_dir: &std::path::Path) -> Box<dyn SecretStore> {
    #[cfg(windows)]
    {
        let _ = config_dir;
        Box::new(CredentialStore)
    }
    #[cfg(not(windows))]
    {
        Box::new(FileStore(config_dir.join("identity.json")))
    }
}

pub struct FileStore(pub PathBuf);

impl SecretStore for FileStore {
    fn load(&self) -> Result<Option<Identity>> {
        match std::fs::read_to_string(&self.0) {
            Ok(s) => Ok(Some(serde_json::from_str(&s)?)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e.into()),
        }
    }

    fn save(&self, id: &Identity) -> Result<()> {
        if let Some(dir) = self.0.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let data = serde_json::to_vec(id)?;
        #[cfg(unix)]
        {
            use std::io::Write;
            use std::os::unix::fs::OpenOptionsExt;
            let mut f = std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(&self.0)?;
            f.write_all(&data)?;
        }
        #[cfg(not(unix))]
        std::fs::write(&self.0, data)?;
        Ok(())
    }

    fn clear(&self) -> Result<()> {
        match std::fs::remove_file(&self.0) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
            _ => Ok(()),
        }
    }
}

#[cfg(windows)]
pub struct CredentialStore;

#[cfg(windows)]
impl CredentialStore {
    fn entry() -> Result<keyring::Entry> {
        Ok(keyring::Entry::new("TossConnector", "identity")?)
    }
}

#[cfg(windows)]
impl SecretStore for CredentialStore {
    fn load(&self) -> Result<Option<Identity>> {
        match Self::entry()?.get_password() {
            Ok(s) => Ok(Some(serde_json::from_str(&s)?)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(e.into()),
        }
    }

    fn save(&self, id: &Identity) -> Result<()> {
        Self::entry()?.set_password(&serde_json::to_string(id)?)?;
        Ok(())
    }

    fn clear(&self) -> Result<()> {
        match Self::entry()?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(e.into()),
        }
    }
}
