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

    #[test]
    fn legacy_config_without_new_settings_deserializes_with_defaults() {
        let legacy = r#"{
            "jtag_transport": "swd",
            "jtag_tck_khz": 2000,
            "jtag_header": "arm20_pin",
            "jtag_custom_cfg": null,
            "jtag_target_cfg": null,
            "cheetah_max_khz": 10000,
            "cheetah_spi_mode": 0,
            "cheetah_bit_order": "msb_first",
            "cheetah_ss_line": 0,
            "cheetah_target_power": false,
            "cheetah_lib_path": null,
            "renesas_family": "r_car_gen34",
            "renesas_baud": 115200,
            "poll_interval_ms": 1500
        }"#;
        let parsed: ProbeConfig = serde_json::from_str(legacy).expect("parse legacy config");
        assert_eq!(parsed.session_log_max_entries, 300);
        assert_eq!(parsed.audit_log_max_events, 2_000);
        assert_eq!(parsed.audit_log_max_age_days, 30);
        assert!(parsed.flash_confirm_live);
        assert!(parsed.usb_hotplug_enabled);
        assert_eq!(parsed.mcp_http_bind, "127.0.0.1:8787");
        assert_eq!(parsed.mcp_task_ttl_mins, 60);
    }
}
