use std::fs;
use std::os::unix::fs::symlink;
use std::path::Path;

use anyhow::{Context, Result};

pub const ADAPTER: &str = include_str!("../../hub_ui.py");
pub fn adapter_source() -> String {
    ADAPTER.replace("@TOSSFRONT_UI_VERSION@", env!("CARGO_PKG_VERSION"))
}

pub const LAUNCHER: &str = include_str!("../../Main.qml");

pub fn write_weather_assets(directory: &Path) -> Result<()> {
    for (name, bytes) in [
        ("sunny.gif", &include_bytes!("../../assets/weather/sunny.gif")[..]),
        ("clear-night.gif", &include_bytes!("../../assets/weather/clear-night.gif")[..]),
        ("cloudy.gif", &include_bytes!("../../assets/weather/cloudy.gif")[..]),
        ("rain.gif", &include_bytes!("../../assets/weather/rain.gif")[..]),
        ("snow.gif", &include_bytes!("../../assets/weather/snow.gif")[..]),
    ] {
        fs::write(directory.join(name), bytes)?;
    }
    Ok(())
}

pub fn install() -> Result<()> {
    let home = dirs::home_dir().context("No home directory for the embedded UI")?;
    install_at(&home.join(".local/share/tossfront-hub/ui"), env!("CARGO_PKG_VERSION"))
}

fn install_at(root: &Path, version: &str) -> Result<()> {
    let directory = root.join(version);
    fs::create_dir_all(&directory)?;
    let staging = tempfile::tempdir_in(root)?;
    let adapter = adapter_source();
    for (name, source) in [("hub_ui.py", adapter.as_str()), ("Main.qml", LAUNCHER)] {
        let file = staging.path().join(name);
        fs::write(&file, source)?;
        fs::rename(file, directory.join(name))?;
    }
    write_weather_assets(&directory)?;
    fs::write(directory.join("weather-credits.md"), include_str!("../../assets/weather/README.md"))?;
    let link = staging.path().join("current");
    symlink(version, &link)?;
    fs::rename(link, root.join("current"))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn switches_current_and_keeps_previous_version() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path().join("ui");
        install_at(&root, "0.6.1")?;
        install_at(&root, "0.6.2")?;
        install_at(&root, "0.6.2")?;
        assert_eq!(fs::read_link(root.join("current"))?, Path::new("0.6.2"));
        assert_eq!(fs::read_to_string(root.join("current/Main.qml"))?, LAUNCHER);
        assert_eq!(fs::read_to_string(root.join("current/hub_ui.py"))?, ADAPTER.replace("@TOSSFRONT_UI_VERSION@", env!("CARGO_PKG_VERSION")));
        assert!(root.join("0.6.1/Main.qml").is_file());
        assert!(fs::read(root.join("current/rain.gif"))?.starts_with(b"GIF89a"));
        Ok(())
    }
}
