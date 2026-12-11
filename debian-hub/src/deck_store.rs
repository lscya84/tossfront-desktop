//! 덱 배치·이미지 저장 / Deck layout and image storage.
//!
//! `<config>/deck/layout.json`, `<config>/deck/images/<sha256>.png`
use std::path::{Path, PathBuf};

use anyhow::{anyhow, bail, Context, Result};
use base64::{engine::general_purpose::STANDARD as B64, Engine};
use sha2::{Digest, Sha256};
use toss_proto::deck::{is_sha, DeckLayout, MAX_IMAGE};

const PNG_MAGIC: &[u8] = b"\x89PNG\r\n\x1a\n";

pub struct DeckStore {
    dir: PathBuf,
}

impl DeckStore {
    pub fn new(config_dir: &Path) -> Result<Self> {
        let dir = config_dir.join("deck");
        std::fs::create_dir_all(dir.join("images"))?;
        Ok(Self { dir })
    }

    fn layout_path(&self) -> PathBuf {
        self.dir.join("layout.json")
    }

    fn image_path(&self, sha: &str) -> PathBuf {
        self.dir.join("images").join(format!("{sha}.png"))
    }

    pub fn load(&self) -> DeckLayout {
        std::fs::read_to_string(self.layout_path())
            .ok()
            .and_then(|s| serde_json::from_str::<DeckLayout>(&s).ok())
            .filter(|l| l.validate().is_ok())
            .unwrap_or_default()
    }

    pub fn has_image(&self, sha: &str) -> bool {
        is_sha(sha) && self.image_path(sha).exists()
    }

    pub fn images(&self) -> Vec<String> {
        let mut v: Vec<String> = std::fs::read_dir(self.dir.join("images"))
            .map(|rd| {
                rd.filter_map(|e| e.ok())
                    .filter_map(|e| e.file_name().to_str().and_then(|n| n.strip_suffix(".png")).map(str::to_string))
                    .filter(|s| is_sha(s))
                    .collect()
            })
            .unwrap_or_default();
        v.sort();
        v
    }

    pub fn read_image(&self, sha: &str) -> Option<Vec<u8>> {
        if !is_sha(sha) {
            return None;
        }
        std::fs::read(self.image_path(sha)).ok()
    }

    /// 이름(sha)·PNG 형식·크기를 확인하고 저장 / Verify name, PNG format and size, then store.
    pub fn put_image(&self, sha: &str, data_b64: &str) -> Result<()> {
        if !is_sha(sha) {
            bail!("이미지 이름 오류 / bad image name");
        }
        if data_b64.len() > MAX_IMAGE * 4 / 3 + 8 {
            bail!("이미지가 너무 큼 / image too large");
        }
        let bytes = B64.decode(data_b64).context("base64")?;
        if bytes.len() > MAX_IMAGE {
            bail!("이미지가 너무 큼 / image too large");
        }
        if !bytes.starts_with(PNG_MAGIC) {
            bail!("PNG가 아님 / not a PNG");
        }
        let got: String = Sha256::digest(&bytes).iter().map(|b| format!("{b:02x}")).collect();
        if got != sha {
            bail!("이미지 확인값 불일치 / image hash mismatch");
        }
        let path = self.image_path(sha);
        if !path.exists() {
            let tmp = path.with_extension("tmp");
            std::fs::write(&tmp, &bytes)?;
            std::fs::rename(&tmp, &path)?;
        }
        Ok(())
    }

    /// 검사 → 이미지 확인 → 한 번에 교체 → 안 쓰는 이미지 정리
    /// Validate → check images → atomic replace → remove unused images.
    pub fn put_layout(&self, layout: &DeckLayout) -> Result<()> {
        layout.validate().map_err(|e| anyhow!(e))?;
        let needed = layout.images();
        if let Some(missing) = needed.iter().find(|s| !self.has_image(s)) {
            bail!("이미지 없음 / missing image {}", &missing[..12]);
        }
        let previous = std::fs::read(self.layout_path());
        match previous {
            Ok(bytes) => {
                let old: DeckLayout = serde_json::from_slice(&bytes).context("기존 배치를 읽을 수 없습니다")?;
                if old != *layout {
                    let mut file = tempfile::NamedTempFile::new_in(&self.dir)?;
                    std::io::Write::write_all(&mut file, &bytes)?;
                    file.as_file().sync_all()?;
                    file.persist(self.layout_path().with_extension("json.previous"))?;
                }
                if old.version != layout.version {
                    let backup = self.layout_path().with_extension(format!("json.{}", old.version));
                    if !backup.exists() {
                        let mut file = tempfile::NamedTempFile::new_in(&self.dir)?;
                        std::io::Write::write_all(&mut file, &bytes)?;
                        file.as_file().sync_all()?;
                        file.persist_noclobber(backup)?;
                    }
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.into()),
        }
        let tmp = self.layout_path().with_extension("tmp");
        std::fs::write(&tmp, serde_json::to_vec_pretty(layout)?)?;
        std::fs::rename(&tmp, self.layout_path())?;
        let mut retained: std::collections::HashSet<_> = needed.into_iter().collect();
        for entry in self.dir.read_dir()? {
            let entry = entry?;
            if !entry.file_name().to_string_lossy().starts_with("layout.json.") {
                continue;
            }
            let Ok(backup) =
                std::fs::read(entry.path()).and_then(|bytes| serde_json::from_slice::<DeckLayout>(&bytes).map_err(std::io::Error::other))
            else {
                return Ok(()); // Keep images when a backup cannot be interpreted.
            };
            retained.extend(backup.images());
        }
        for sha in self.images() {
            if !retained.contains(&sha) {
                let _ = std::fs::remove_file(self.image_path(&sha));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use toss_proto::deck::{DeckKey, KeyAction, Mask};

    fn png() -> (String, String) {
        let mut bytes = PNG_MAGIC.to_vec();
        bytes.extend_from_slice(b"rest");
        let sha: String = Sha256::digest(&bytes).iter().map(|b| format!("{b:02x}")).collect();
        (sha, B64.encode(bytes))
    }

    #[test]
    fn image_and_layout_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let store = DeckStore::new(dir.path()).unwrap();
        let (sha, data) = png();
        assert!(store.put_image(&"0".repeat(64), &data).is_err());
        assert!(store.put_image(&sha, &B64.encode(b"not png")).is_err());
        let mut layout = DeckLayout::default();
        layout.pages[0].keys.push(DeckKey {
            id: "k1".into(),
            slot: 0,
            width: None,
            appearance: None,
            height: None,
            label: "a".into(),
            show_label: true,
            image: Some(sha.clone()),
            source: None,
            mask: Mask::Circle,
            bg: None,
            action: KeyAction::None,
        });
        assert!(store.put_layout(&layout).is_err(), "image must exist first");
        store.put_image(&sha, &data).unwrap();
        store.put_layout(&layout).unwrap();
        assert_eq!(store.load(), layout);
        // The previous layout retains its images.
        store.put_layout(&DeckLayout::default()).unwrap();
        assert!(store.has_image(&sha));
        let backup = std::fs::read(store.layout_path().with_extension("json.previous")).unwrap();
        assert_eq!(serde_json::from_slice::<DeckLayout>(&backup).unwrap(), layout);
        let mut next = DeckLayout::default();
        next.pages[0].name = "next".into();
        store.put_layout(&next).unwrap();
        assert!(store.images().is_empty());
    }
}
