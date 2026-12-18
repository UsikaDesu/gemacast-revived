//! Persistent LAN-device trust stored beside `config.json`.
//!
//! The file contains public keys only. Bearer tokens and proof challenges stay
//! in memory and are rotated for every connection.

use std::collections::{HashMap, HashSet};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use gemacast_core::domain::types::DeviceId;
use serde::{Deserialize, Serialize};

fn now_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TrustedDevice {
    pub device_id: DeviceId,
    pub device_name: String,
    /// Base64-encoded SEC1 uncompressed P-256 public point.
    pub public_key: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_seen_unix: Option<u64>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct TrustedDeviceFile {
    #[serde(default)]
    pc_certificate_fingerprint: Option<String>,
    #[serde(default)]
    devices: Vec<TrustedDevice>,
}

#[derive(Default)]
struct TrustedDeviceState {
    pc_certificate_fingerprint: Option<String>,
    devices: HashMap<DeviceId, TrustedDevice>,
    revoked: std::collections::HashSet<DeviceId>,
}

#[derive(Clone)]
pub struct TrustedDeviceStore {
    path: Option<PathBuf>,
    state: Arc<Mutex<TrustedDeviceState>>,
}

impl TrustedDeviceStore {
    pub fn load_default() -> Self {
        Self::load(crate::config::trusted_devices_path())
    }

    pub fn load(path: PathBuf) -> Self {
        let file = std::fs::read_to_string(&path)
            .ok()
            .and_then(|contents| serde_json::from_str::<TrustedDeviceFile>(&contents).ok())
            .unwrap_or_default();
        Self {
            path: Some(path),
            state: Arc::new(Mutex::new(TrustedDeviceState {
                pc_certificate_fingerprint: file.pc_certificate_fingerprint,
                devices: file
                    .devices
                    .into_iter()
                    .map(|device| (device.device_id.clone(), device))
                    .collect(),
                revoked: std::collections::HashSet::new(),
            })),
        }
    }

    #[cfg(test)]
    pub fn in_memory() -> Self {
        Self {
            path: None,
            state: Arc::new(Mutex::new(TrustedDeviceState {
                pc_certificate_fingerprint: Some("test-pc-certificate".into()),
                devices: HashMap::new(),
                revoked: std::collections::HashSet::new(),
            })),
        }
    }

    /// Bind this allowlist to the persistent PC certificate.
    ///
    /// Phone trust cannot survive a PC identity rotation: the comparison code
    /// would otherwise have no matching PC-side prompt. A missing or changed
    /// fingerprint therefore clears the old allowlist before the control
    /// server starts.
    pub fn bind_pc_identity(&self, fingerprint: &str) -> io::Result<()> {
        let mut state = self
            .state
            .lock()
            .map_err(|_| io::Error::other("trusted-device store is unavailable"))?;
        if state.pc_certificate_fingerprint.as_deref() == Some(fingerprint) {
            return Ok(());
        }
        let previous_fingerprint = state.pc_certificate_fingerprint.replace(fingerprint.into());
        let previous_devices = std::mem::take(&mut state.devices);
        let previous_revoked = std::mem::take(&mut state.revoked);
        if let Some(path) = self.path.as_deref()
            && let Err(error) = save_state(path, &state)
        {
            state.pc_certificate_fingerprint = previous_fingerprint;
            state.devices = previous_devices;
            state.revoked = previous_revoked;
            return Err(error);
        }
        Ok(())
    }

    pub fn is_trusted(&self, device_id: &DeviceId, public_key: &str) -> bool {
        self.state
            .lock()
            .ok()
            .filter(|state| !state.revoked.contains(device_id))
            .and_then(|state| state.devices.get(device_id).cloned())
            .is_some_and(|device| {
                constant_time_eq(device.public_key.as_bytes(), public_key.as_bytes())
            })
    }

    pub fn public_key(&self, device_id: &DeviceId) -> Option<String> {
        self.state.lock().ok().and_then(|state| {
            if state.revoked.contains(device_id) {
                return None;
            }
            state
                .devices
                .get(device_id)
                .map(|device| device.public_key.clone())
        })
    }

    /// Return all currently trusted (non-revoked) devices sorted by name then ID.
    pub fn list(&self) -> Vec<TrustedDevice> {
        let Ok(state) = self.state.lock() else {
            return Vec::new();
        };
        let mut devices: Vec<TrustedDevice> = state
            .devices
            .values()
            .filter(|d| !state.revoked.contains(&d.device_id))
            .cloned()
            .collect();
        devices.sort_by(|left, right| {
            left.device_name
                .to_lowercase()
                .cmp(&right.device_name.to_lowercase())
                .then_with(|| left.device_id.0.cmp(&right.device_id.0))
        });
        devices
    }

    pub fn trust(
        &self,
        device_id: DeviceId,
        device_name: String,
        public_key: String,
    ) -> io::Result<()> {
        self.trust_and_prune_offline_same_name(device_id, device_name, public_key, &HashSet::new())
            .map(|_| ())
    }

    /// Trust a newly approved device and automatically prune any *offline* stale entries
    /// sharing the same `device_name` (case-insensitive) — prevents duplicate "POCO F4" rows
    /// when a phone reinstalls the APK or switches package/keystore, without ever touching
    /// currently connected devices.
    pub fn trust_and_prune_offline_same_name(
        &self,
        device_id: DeviceId,
        device_name: String,
        public_key: String,
        active_ids: &HashSet<DeviceId>,
    ) -> io::Result<usize> {
        let mut state = self
            .state
            .lock()
            .map_err(|_| io::Error::other("trusted-device store is unavailable"))?;
        if state.pc_certificate_fingerprint.is_none() {
            return Err(io::Error::other(
                "trusted-device store is not bound to a PC identity",
            ));
        }
        let was_revoked = state.revoked.remove(&device_id);
        let normalized_name = device_name.trim().to_lowercase();
        let stale_same_name: Vec<TrustedDevice> = if normalized_name.is_empty() {
            Vec::new()
        } else {
            state
                .devices
                .values()
                .filter(|existing| {
                    existing.device_id != device_id
                        && !active_ids.contains(&existing.device_id)
                        && existing.device_name.trim().to_lowercase() == normalized_name
                })
                .cloned()
                .collect()
        };
        for stale in &stale_same_name {
            state.devices.remove(&stale.device_id);
        }

        let previous = state.devices.insert(
            device_id.clone(),
            TrustedDevice {
                device_id: device_id.clone(),
                device_name,
                public_key,
                last_seen_unix: Some(now_unix_secs()),
            },
        );
        if let Some(path) = self.path.as_deref()
            && let Err(error) = save_state(path, &state)
        {
            if was_revoked {
                state.revoked.insert(device_id.clone());
            }
            match previous {
                Some(device) => {
                    state.devices.insert(device_id, device);
                }
                None => {
                    state.devices.remove(&device_id);
                }
            }
            for stale in stale_same_name {
                state.devices.insert(stale.device_id.clone(), stale);
            }
            return Err(error);
        }
        Ok(stale_same_name.len())
    }

    /// Refresh `last_seen_unix` (and updated display name) when an already-trusted phone reconnects.
    pub fn touch(&self, device_id: &DeviceId, device_name: &str) {
        let Ok(mut state) = self.state.lock() else {
            return;
        };
        let Some(entry) = state.devices.get_mut(device_id) else {
            return;
        };
        entry.last_seen_unix = Some(now_unix_secs());
        if !device_name.trim().is_empty() && entry.device_name != device_name {
            entry.device_name = device_name.to_string();
        }
        if let Some(path) = self.path.as_deref() {
            let _ = save_state(path, &state);
        }
    }

    /// Remove all trusted devices that are not currently connected.
    pub fn forget_inactive(&self, active_ids: &HashSet<DeviceId>) -> io::Result<Vec<DeviceId>> {
        let mut state = self
            .state
            .lock()
            .map_err(|_| io::Error::other("trusted-device store is unavailable"))?;
        let removed: Vec<TrustedDevice> = state
            .devices
            .values()
            .filter(|d| !active_ids.contains(&d.device_id))
            .cloned()
            .collect();
        if removed.is_empty() {
            return Ok(Vec::new());
        }
        let removed_ids: Vec<DeviceId> = removed.iter().map(|d| d.device_id.clone()).collect();
        for id in &removed_ids {
            state.devices.remove(id);
            state.revoked.insert(id.clone());
        }
        if let Some(path) = self.path.as_deref()
            && let Err(error) = save_state(path, &state)
        {
            return Err(error);
        }
        for id in &removed_ids {
            state.revoked.remove(id);
        }
        Ok(removed_ids)
    }

    pub fn forget(&self, device_id: &DeviceId) -> io::Result<bool> {
        let mut state = self
            .state
            .lock()
            .map_err(|_| io::Error::other("trusted-device store is unavailable"))?;
        let removed = state.devices.remove(device_id);
        let already_revoked = !state.revoked.insert(device_id.clone());
        if removed.is_none() && !already_revoked {
            state.revoked.remove(device_id);
            return Ok(false);
        }
        if let Some(path) = self.path.as_deref()
            && let Err(error) = save_state(path, &state)
        {
            tracing::error!(
                ?device_id,
                %error,
                "trusted-device removal was not persisted; keeping it revoked in memory"
            );
            return Err(error);
        }
        state.revoked.remove(device_id);
        Ok(true)
    }
}

fn save_state(path: &Path, state: &TrustedDeviceState) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut devices: Vec<_> = state.devices.values().cloned().collect();
    devices.sort_by(|left, right| left.device_id.0.cmp(&right.device_id.0));
    let json = serde_json::to_vec_pretty(&TrustedDeviceFile {
        pc_certificate_fingerprint: state.pc_certificate_fingerprint.clone(),
        devices,
    })
    .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
    let tmp_path = path.with_extension("json.tmp");
    std::fs::write(&tmp_path, json)?;
    std::fs::rename(tmp_path, path)
}

fn constant_time_eq(left: &[u8], right: &[u8]) -> bool {
    left.len() == right.len()
        && left
            .iter()
            .zip(right)
            .fold(0u8, |difference, (left, right)| difference | (left ^ right))
            == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_path(name: &str) -> PathBuf {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        std::env::temp_dir()
            .join("gemacast-trusted-device-tests")
            .join(format!("{name}-{}-{unique}.json", std::process::id()))
    }

    #[test]
    fn trust_should_survive_reload_and_forget_should_remove_it() {
        let path = temp_path("round-trip");
        let device_id = DeviceId("phone-1".into());
        let store = TrustedDeviceStore::load(path.clone());
        store.bind_pc_identity("pc-certificate").unwrap();
        store
            .trust(device_id.clone(), "Phone".into(), "public-key".into())
            .unwrap();

        let reloaded = TrustedDeviceStore::load(path.clone());
        reloaded.bind_pc_identity("pc-certificate").unwrap();
        assert!(reloaded.is_trusted(&device_id, "public-key"));
        assert!(reloaded.forget(&device_id).unwrap());
        assert!(!TrustedDeviceStore::load(path.clone()).is_trusted(&device_id, "public-key"));
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn malformed_file_should_fall_back_to_an_empty_store() {
        let path = temp_path("malformed");
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).unwrap();
        }
        std::fs::write(&path, b"not json").unwrap();

        let store = TrustedDeviceStore::load(path.clone());
        assert!(!store.is_trusted(&DeviceId("phone-1".into()), "key"));
        store.bind_pc_identity("pc-certificate").unwrap();
        store
            .trust(DeviceId("phone-1".into()), "Phone".into(), "key".into())
            .unwrap();
        assert!(
            TrustedDeviceStore::load(path.clone()).is_trusted(&DeviceId("phone-1".into()), "key")
        );
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn identity_rotation_should_clear_persisted_device_trust() {
        let path = temp_path("identity-rotation");
        let device_id = DeviceId("phone-1".into());
        let store = TrustedDeviceStore::load(path.clone());
        store.bind_pc_identity("old-certificate").unwrap();
        store
            .trust(device_id.clone(), "Phone".into(), "public-key".into())
            .unwrap();

        let reloaded = TrustedDeviceStore::load(path.clone());
        reloaded.bind_pc_identity("new-certificate").unwrap();

        assert!(!reloaded.is_trusted(&device_id, "public-key"));
        assert!(!TrustedDeviceStore::load(path.clone()).is_trusted(&device_id, "public-key"));
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn failed_forget_should_stay_revoked_and_allow_a_persistence_retry() {
        let path = temp_path("failed-forget");
        let device_id = DeviceId("phone-1".into());
        let store = TrustedDeviceStore::load(path.clone());
        store.bind_pc_identity("pc-certificate").unwrap();
        store
            .trust(device_id.clone(), "Phone".into(), "public-key".into())
            .unwrap();

        let blocked_tmp_path = path.with_extension("json.tmp");
        std::fs::create_dir_all(&blocked_tmp_path).unwrap();
        assert!(store.forget(&device_id).is_err());
        assert!(!store.is_trusted(&device_id, "public-key"));
        assert_eq!(store.public_key(&device_id), None);

        std::fs::remove_dir(&blocked_tmp_path).unwrap();
        assert!(store.forget(&device_id).unwrap());
        assert!(!TrustedDeviceStore::load(path.clone()).is_trusted(&device_id, "public-key"));
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn re_pairing_same_name_prunes_offline_stale_entries_but_keeps_active() {
        let store = TrustedDeviceStore::in_memory();
        let old_offline = DeviceId("old-poco-1".into());
        let active_other = DeviceId("active-poco-2".into());
        let new_reinstall = DeviceId("new-poco-3".into());

        store
            .trust(old_offline.clone(), "POCO F4".into(), "key-1".into())
            .unwrap();
        store
            .trust_and_prune_offline_same_name(
                active_other.clone(),
                "POCO F4".into(),
                "key-2".into(),
                &HashSet::from([old_offline.clone()]),
            )
            .unwrap();
        assert_eq!(store.list().len(), 2);

        // Now active_other is connected, old_offline is offline; new_reinstall arrives with same name.
        let pruned = store
            .trust_and_prune_offline_same_name(
                new_reinstall.clone(),
                "POCO F4".into(),
                "key-3".into(),
                &HashSet::from([active_other.clone()]),
            )
            .unwrap();
        assert_eq!(pruned, 1);
        assert!(!store.is_trusted(&old_offline, "key-1"));
        assert!(store.is_trusted(&active_other, "key-2"));
        assert!(store.is_trusted(&new_reinstall, "key-3"));
    }

    #[test]
    fn forget_inactive_removes_only_offline_devices() {
        let store = TrustedDeviceStore::in_memory();
        let active = DeviceId("active-1".into());
        let offline = DeviceId("offline-1".into());
        store
            .trust(active.clone(), "POCO F4".into(), "k1".into())
            .unwrap();
        store
            .trust(offline.clone(), "Old Phone".into(), "k2".into())
            .unwrap();

        let removed = store
            .forget_inactive(&HashSet::from([active.clone()]))
            .unwrap();
        assert_eq!(removed, vec![offline.clone()]);
        assert!(store.is_trusted(&active, "k1"));
        assert!(!store.is_trusted(&offline, "k2"));
    }
}
