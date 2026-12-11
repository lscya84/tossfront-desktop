use std::path::Path;

use anyhow::{bail, Context, Result};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use toss_proto::{deck::DeckLayout, PROTOCOL_VERSION};

const VERSION: &str = env!("CARGO_PKG_VERSION");
const REQUIRED: [&str; 3] = ["toss-connector-x64.msi", "tossfront-hub-aarch64", "tossfront-hub-aarch64.sha256"];

fn manifest(dir: &Path) -> Result<Value> {
    let mut assets = serde_json::Map::new();
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let name = entry.file_name().into_string().map_err(|_| anyhow::anyhow!("non-UTF-8 asset name"))?;
        if name != "manifest.json" && entry.file_type()?.is_file() {
            let mut file = std::fs::File::open(entry.path())?;
            let mut hash = Sha256::new();
            std::io::copy(&mut file, &mut hash)?;
            assets.insert(name, json!(format!("{:x}", hash.finalize())));
        }
    }
    for name in REQUIRED {
        if !assets.contains_key(name) {
            bail!("required release asset missing: {name}");
        }
    }
    Ok(json!({
        "version": VERSION,
        "protocol": PROTOCOL_VERSION,
        "deck_schema": DeckLayout::default().version,
        "min_connector": VERSION,
        "min_hub": VERSION,
        "assets": assets,
    }))
}

fn main() -> Result<()> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let [mode, dir] = args.as_slice() else { bail!("usage: release_manifest write|check <asset-dir>") };
    let dir = Path::new(dir);
    let path = dir.join("manifest.json");
    let expected = manifest(dir)?;
    match mode.to_str() {
        Some("write") => {
            std::fs::write(path, format!("{}\n", serde_json::to_string_pretty(&expected)?))?;
        }
        Some("check") => {
            let actual: Value = serde_json::from_slice(&std::fs::read(&path).with_context(|| format!("read {}", path.display()))?)?;
            if actual["deck_schema"] != expected["deck_schema"] {
                bail!("manifest deck_schema {} does not match DeckLayout.version {}", actual["deck_schema"], expected["deck_schema"]);
            }
            if actual != expected {
                bail!("manifest version, fields, or asset hashes do not match the release");
            }
        }
        _ => bail!("usage: release_manifest write|check <asset-dir>"),
    }
    Ok(())
}
