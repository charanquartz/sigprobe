use crate::model::ProbeConfig;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

pub fn default_config_path() -> PathBuf {
    if let Ok(xdg) = std::env::var("XDG_CONFIG_HOME")
        && !xdg.trim().is_empty()
    {
        return PathBuf::from(xdg).join("sigprobe").join("config.json");
    }
    let home = std::env::var("HOME").unwrap_or_else(|_| ".".into());
    PathBuf::from(home)
        .join(".config")
        .join("sigprobe")
        .join("config.json")
}

pub fn load_config_from(path: &Path) -> ProbeConfig {
    let Ok(raw) = fs::read_to_string(path) else {
        return ProbeConfig::default();
    };
    serde_json::from_str(&raw).unwrap_or_default()
}

pub fn save_config_to(path: &Path, config: &ProbeConfig) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let json = serde_json::to_string_pretty(config)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    fs::write(path, json)
}

pub fn load_default_config() -> ProbeConfig {
    load_config_from(&default_config_path())
}

pub fn save_default_config(config: &ProbeConfig) -> io::Result<()> {
    save_config_to(&default_config_path(), config)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{CustomUsbRule, JtagHeaderLayout, JtagTransport, RenesasFamily, TargetKind};

    #[test]
    fn config_round_trip_preserves_aliases_and_custom_rules() {
        let dir = std::env::temp_dir().join(format!("sigprobe-cfg-test-{}", std::process::id()));
        let path = dir.join("config.json");

        let mut cfg = ProbeConfig {
            jtag_transport: JtagTransport::Swd,
            jtag_tck_khz: 4_000,
            jtag_header: JtagHeaderLayout::Arm20Pin,
            cheetah_spi_mode: 3,
            cheetah_target_power: true,
            renesas_family: RenesasFamily::Rh850,
            renesas_baud: 921_600,
            poll_interval_ms: 500,
            ..ProbeConfig::default()
        };
        cfg.device_aliases
            .insert("jtag:1366:0101:000801945210".into(), "Bay-1 R-Car".into());
        cfg.custom_usb_rules.push(CustomUsbRule {
            vid: 0x1234,
            pid: Some(0x5678),
            target: TargetKind::Renesas,
            label: "Internal Renesas Bring-Up Fixture".into(),
        });

        save_config_to(&path, &cfg).expect("save config");
        let loaded = load_config_from(&path);
        assert_eq!(loaded, cfg);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn missing_or_corrupt_config_falls_back_to_default() {
        let missing = PathBuf::from("/nonexistent/sigprobe/config.json");
        assert_eq!(load_config_from(&missing), ProbeConfig::default());
    }
}
