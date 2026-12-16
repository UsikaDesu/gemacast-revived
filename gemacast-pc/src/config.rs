//! Persistent user configuration stored as JSON.
//!
//! Config path: `<config_dir>/gemacast/config.json`
//!
//! - **Windows**: `C:\Users\<user>\AppData\Roaming\gemacast\config.json`
//! - **Linux**:   `~/.config/gemacast/config.json`
//! - **macOS**:   `~/Library/Application Support/gemacast/config.json`

use gemacast_core::adapters::output_volume::OutputDeviceInfo;
use serde::{Deserialize, Serialize};
use std::io;
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

static CONFIG_IO_LOCK: Mutex<()> = Mutex::new(());
static CONFIG_TMP_SEQ: AtomicU64 = AtomicU64::new(0);

use crate::auto_mute::{PcOutputMode, find_preferred_virtual_output};

/// Persistent user preferences.
///
/// Unknown keys in the JSON file are silently ignored (forward-compatible).
/// Missing keys use `#[serde(default)]` so old config files from before a
/// field was added just get the default value.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UserConfig {
    /// Launch the application automatically when the user logs in.
    #[serde(default = "default_true")]
    pub launch_on_startup: bool,

    /// Whether the one-time "running in background" welcome dialog has been shown.
    #[serde(default)]
    pub welcome_dialog_shown: bool,

    /// Preferred UI color theme for the desktop control window.
    #[serde(default = "default_true")]
    pub dark_mode: bool,

    /// Start hidden in the system tray instead of opening the control window.
    #[serde(default)]
    pub start_minimized: bool,

    /// Legacy flag kept for backward compatibility with older config files.
    #[serde(default)]
    pub mute_pc_while_streaming: bool,

    /// How Gemacast handles PC audio output while streaming is active.
    #[serde(default)]
    pub pc_output_mode: PcOutputMode,

    /// Windows playback device ID used when `pc_output_mode == SwitchOutputDevice`.
    #[serde(default)]
    pub streaming_output_device_id: Option<String>,

    /// Whether the user has explicitly selected a PC output mode.
    ///
    /// When `false` and a virtual audio output (e.g. VB-CABLE) is detected,
    /// Gemacast automatically enables `SwitchOutputDevice` targeting it.
    #[serde(default)]
    pub pc_output_mode_user_configured: bool,
}

impl UserConfig {
    /// Resolve the effective output routing mode, honoring legacy `mute_pc_while_streaming`.
    pub fn effective_output_mode(&self) -> PcOutputMode {
        if self.pc_output_mode == PcOutputMode::Normal && self.mute_pc_while_streaming {
            PcOutputMode::MuteHardware
        } else {
            self.pc_output_mode
        }
    }

    /// Automatically enable `SwitchOutputDevice` targeting a detected virtual output
    /// if the user has not explicitly overridden the mode (or left the target unset).
    ///
    /// Returns `true` when the configuration was updated.
    pub fn auto_select_virtual_output(&mut self, devices: &[OutputDeviceInfo]) -> bool {
        let Some(virtual_dev) = find_preferred_virtual_output(devices) else {
            return false;
        };

        let should_auto_enable = !self.pc_output_mode_user_configured
            && self.effective_output_mode() == PcOutputMode::Normal;
        let missing_switch_target = self.pc_output_mode == PcOutputMode::SwitchOutputDevice
            && self
                .streaming_output_device_id
                .as_deref()
                .is_none_or(|id| !devices.iter().any(|d| d.id == id));

        if should_auto_enable || missing_switch_target {
            self.pc_output_mode = PcOutputMode::SwitchOutputDevice;
            self.mute_pc_while_streaming = false;
            self.streaming_output_device_id = Some(virtual_dev.id.clone());
            return true;
        }
        false
    }
}

fn default_true() -> bool {
    true
}

impl Default for UserConfig {
    fn default() -> Self {
        Self {
            launch_on_startup: true,
            welcome_dialog_shown: false,
            dark_mode: true,
            start_minimized: false,
            mute_pc_while_streaming: false,
            pc_output_mode: PcOutputMode::Normal,
            streaming_output_device_id: None,
            pc_output_mode_user_configured: false,
        }
    }
}

/// Returns the path to the config file.
///
/// Falls back to `./gemacast/config.json` if the OS config directory
/// cannot be determined (shouldn't happen on any supported platform).
pub fn config_path() -> PathBuf {
    dirs::config_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("gemacast")
        .join("config.json")
}

/// Returns the persistent LAN allowlist path beside `config.json`.
pub fn trusted_devices_path() -> PathBuf {
    config_path().with_file_name("trusted-devices.json")
}

/// Returns the persistent PC TLS private-key path beside `config.json`.
pub fn pc_identity_key_path() -> PathBuf {
    config_path().with_file_name("pc-identity-key.der")
}

/// Returns the persistent PC TLS certificate path beside `config.json`.
pub fn pc_identity_cert_path() -> PathBuf {
    config_path().with_file_name("pc-identity-cert.der")
}

fn load_config_unlocked() -> UserConfig {
    let path = config_path();
    match std::fs::read_to_string(&path) {
        Ok(contents) => serde_json::from_str(&contents).unwrap_or_default(),
        Err(_) => UserConfig::default(),
    }
}

fn save_config_unlocked(config: &UserConfig) -> io::Result<()> {
    let path = config_path();
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }

    let json = serde_json::to_string_pretty(config)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;

    // Atomic write using a unique sibling temp file to prevent concurrent rename races.
    let seq = CONFIG_TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp_path = path.with_extension(format!("json.{}.{seq}.tmp", std::process::id()));
    std::fs::write(&tmp_path, json.as_bytes())?;
    if let Err(err) = std::fs::rename(&tmp_path, &path) {
        let _ = std::fs::remove_file(&tmp_path);
        return Err(err);
    }

    Ok(())
}

/// Load config from disk, falling back to defaults on any error.
pub fn load_config() -> UserConfig {
    let _guard = CONFIG_IO_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    load_config_unlocked()
}

/// Save config to disk atomically (write to unique temp file, then rename).
///
/// Creates parent directories if they don't exist.
pub fn save_config(config: &UserConfig) -> io::Result<()> {
    let _guard = CONFIG_IO_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    save_config_unlocked(config)
}

/// Atomically load, mutate, and save `config.json` under the process-wide config lock.
pub fn update_config(mutate: impl FnOnce(&mut UserConfig)) -> io::Result<UserConfig> {
    let _guard = CONFIG_IO_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let mut cfg = load_config_unlocked();
    mutate(&mut cfg);
    save_config_unlocked(&cfg)?;
    Ok(cfg)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_config_should_have_launch_on_startup_true() {
        let cfg = UserConfig::default();
        assert!(cfg.launch_on_startup);
        assert!(!cfg.welcome_dialog_shown);
    }

    #[test]
    fn should_deserialize_empty_json_to_defaults() {
        let cfg: UserConfig = serde_json::from_str("{}").unwrap();
        assert!(cfg.launch_on_startup);
        assert!(!cfg.welcome_dialog_shown);
    }

    #[test]
    fn should_deserialize_partial_json_keeping_defaults_for_missing_fields() {
        let cfg: UserConfig = serde_json::from_str(r#"{"welcome_dialog_shown": true}"#).unwrap();
        assert!(cfg.launch_on_startup); // default
        assert!(cfg.welcome_dialog_shown); // overridden
    }

    #[test]
    fn should_round_trip_through_json() {
        let original = UserConfig {
            launch_on_startup: false,
            welcome_dialog_shown: true,
            dark_mode: false,
            start_minimized: true,
            mute_pc_while_streaming: false,
            pc_output_mode: PcOutputMode::SwitchOutputDevice,
            streaming_output_device_id: Some("{0.0.0.00000000}.{vb-cable}".into()),
            pc_output_mode_user_configured: true,
        };
        let json = serde_json::to_string(&original).unwrap();
        let restored: UserConfig = serde_json::from_str(&json).unwrap();
        assert_eq!(original.launch_on_startup, restored.launch_on_startup);
        assert_eq!(original.welcome_dialog_shown, restored.welcome_dialog_shown);
        assert_eq!(original.dark_mode, restored.dark_mode);
        assert_eq!(original.start_minimized, restored.start_minimized);
        assert_eq!(original.pc_output_mode, restored.pc_output_mode);
        assert_eq!(
            original.streaming_output_device_id,
            restored.streaming_output_device_id
        );
    }

    #[test]
    fn should_ignore_unknown_fields() {
        let cfg: UserConfig =
            serde_json::from_str(r#"{"launch_on_startup": false, "future_field": 42}"#).unwrap();
        assert!(!cfg.launch_on_startup);
    }

    #[test]
    fn auto_select_virtual_output_enables_switch_mode_unless_user_overrode() {
        let devices = vec![
            OutputDeviceInfo {
                id: "hw-1".into(),
                name: "Headphones (Realtek)".into(),
                is_default: true,
            },
            OutputDeviceInfo {
                id: "vb-1".into(),
                name: "CABLE Input (VB-Audio Virtual Cable)".into(),
                is_default: false,
            },
        ];

        let mut fresh = UserConfig::default();
        assert!(fresh.auto_select_virtual_output(&devices));
        assert_eq!(fresh.pc_output_mode, PcOutputMode::SwitchOutputDevice);
        assert_eq!(fresh.streaming_output_device_id.as_deref(), Some("vb-1"));

        let mut manual_normal = UserConfig {
            pc_output_mode: PcOutputMode::Normal,
            pc_output_mode_user_configured: true,
            ..Default::default()
        };
        assert!(!manual_normal.auto_select_virtual_output(&devices));
        assert_eq!(manual_normal.pc_output_mode, PcOutputMode::Normal);
    }
}
