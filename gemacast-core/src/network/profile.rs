//! OS network profile classification (Public / Private / Domain).
//!
//! On Windows, queries `INetworkListManager` via COM to detect whether the
//! active network is marked as a **Public** (untrusted) profile so the desktop
//! app can pause LAN streaming until the user explicitly approves it.

/// Trust category of the active OS network profile.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum NetworkProfileCategory {
    Public,
    Private,
    Domain,
    #[default]
    Unknown,
}

/// Active network profile reported by the OS.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct NetworkProfileInfo {
    pub name: Option<String>,
    pub category: NetworkProfileCategory,
}

impl NetworkProfileInfo {
    pub fn is_public(&self) -> bool {
        self.category == NetworkProfileCategory::Public
    }
}

/// Pick the effective network profile from a list of `(name, category, is_internet)` tuples.
///
/// Prefers internet-connected profiles so local-only virtual adapters (VirtualBox,
/// Hyper-V, etc.) do not trigger false Public Wi-Fi warnings. Among candidate
/// profiles, any `Public` profile wins (fail-safe).
#[cfg(any(target_os = "windows", test))]
fn classify_connected_networks(
    networks: &[(String, NetworkProfileCategory, bool)],
) -> NetworkProfileInfo {
    let internet_nets: Vec<&(String, NetworkProfileCategory, bool)> = networks
        .iter()
        .filter(|(_, _, is_internet)| *is_internet)
        .collect();

    let candidates: Vec<&(String, NetworkProfileCategory, bool)> = if !internet_nets.is_empty() {
        internet_nets
    } else {
        let named: Vec<_> = networks
            .iter()
            .filter(|(name, _, _)| !name.eq_ignore_ascii_case("Unidentified network"))
            .collect();
        if !named.is_empty() {
            named
        } else {
            networks.iter().collect()
        }
    };

    if let Some((name, _, _)) = candidates
        .iter()
        .find(|(_, cat, _)| *cat == NetworkProfileCategory::Public)
    {
        return NetworkProfileInfo {
            name: (!name.is_empty()).then(|| name.clone()),
            category: NetworkProfileCategory::Public,
        };
    }

    if let Some((name, _, _)) = candidates
        .iter()
        .find(|(_, cat, _)| *cat == NetworkProfileCategory::Domain)
    {
        return NetworkProfileInfo {
            name: (!name.is_empty()).then(|| name.clone()),
            category: NetworkProfileCategory::Domain,
        };
    }

    if let Some((name, _, _)) = candidates
        .iter()
        .find(|(_, cat, _)| *cat == NetworkProfileCategory::Private)
    {
        return NetworkProfileInfo {
            name: (!name.is_empty()).then(|| name.clone()),
            category: NetworkProfileCategory::Private,
        };
    }

    NetworkProfileInfo::default()
}

/// Detect the current OS network profile category (`Public`, `Private`, `Domain`, or `Unknown`).
#[cfg(target_os = "windows")]
pub fn detect_network_profile() -> NetworkProfileInfo {
    // Run the COM query on a dedicated worker thread so we never initialize
    // COINIT_MULTITHREADED on the caller's thread (winit/eframe's main UI thread
    // requires STA via OleInitialize and panics with RPC_E_CHANGED_MODE if MTA
    // was initialized first).
    std::thread::spawn(|| unsafe { detect_windows_network_profile() }.unwrap_or_default())
        .join()
        .unwrap_or_default()
}

#[cfg(not(target_os = "windows"))]
pub fn detect_network_profile() -> NetworkProfileInfo {
    NetworkProfileInfo::default()
}

#[cfg(target_os = "windows")]
unsafe fn detect_windows_network_profile() -> Result<NetworkProfileInfo, windows::core::Error> {
    use windows::Win32::{
        Foundation::VARIANT_TRUE,
        Networking::NetworkListManager::{
            INetwork, INetworkListManager, NLM_ENUM_NETWORK_CONNECTED,
            NLM_NETWORK_CATEGORY_DOMAIN_AUTHENTICATED, NLM_NETWORK_CATEGORY_PRIVATE,
            NLM_NETWORK_CATEGORY_PUBLIC, NetworkListManager,
        },
        System::Com::{
            CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize,
        },
    };

    struct ComGuard(bool);
    impl Drop for ComGuard {
        fn drop(&mut self) {
            if self.0 {
                unsafe { CoUninitialize() };
            }
        }
    }

    unsafe {
        let com_initialized = CoInitializeEx(None, COINIT_MULTITHREADED).is_ok();
        let _com_guard = ComGuard(com_initialized);

        let manager: INetworkListManager = CoCreateInstance(&NetworkListManager, None, CLSCTX_ALL)?;
        let enumerator = manager.GetNetworks(NLM_ENUM_NETWORK_CONNECTED)?;

        let mut collected = Vec::new();
        loop {
            let mut batch: [Option<INetwork>; 1] = [None];
            let mut fetched = 0u32;
            let hr = enumerator.Next(&mut batch, Some(&mut fetched));
            if hr.is_err() || fetched == 0 {
                break;
            }
            let Some(network) = batch[0].take() else {
                break;
            };

            let name = network
                .GetName()
                .map(|bstr| bstr.to_string())
                .unwrap_or_default();
            let category = match network.GetCategory() {
                Ok(c) if c == NLM_NETWORK_CATEGORY_PUBLIC => NetworkProfileCategory::Public,
                Ok(c) if c == NLM_NETWORK_CATEGORY_PRIVATE => NetworkProfileCategory::Private,
                Ok(c) if c == NLM_NETWORK_CATEGORY_DOMAIN_AUTHENTICATED => {
                    NetworkProfileCategory::Domain
                }
                _ => NetworkProfileCategory::Unknown,
            };
            let is_internet = network
                .IsConnectedToInternet()
                .map(|v| v == VARIANT_TRUE)
                .unwrap_or(false);

            collected.push((name, category, is_internet));
        }

        Ok(classify_connected_networks(&collected))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ignores_non_internet_virtual_public_adapter_when_private_internet_is_active() {
        let nets = vec![
            (
                "Unidentified network".to_string(),
                NetworkProfileCategory::Public,
                false,
            ),
            (
                "39D 5G 2".to_string(),
                NetworkProfileCategory::Private,
                true,
            ),
        ];
        let info = classify_connected_networks(&nets);
        assert_eq!(info.category, NetworkProfileCategory::Private);
        assert_eq!(info.name.as_deref(), Some("39D 5G 2"));
        assert!(!info.is_public());
    }

    #[test]
    fn flags_public_internet_wifi_fail_safe() {
        let nets = vec![
            ("HomeLAN".to_string(), NetworkProfileCategory::Private, true),
            (
                "Cafe Free WiFi".to_string(),
                NetworkProfileCategory::Public,
                true,
            ),
        ];
        let info = classify_connected_networks(&nets);
        assert_eq!(info.category, NetworkProfileCategory::Public);
        assert_eq!(info.name.as_deref(), Some("Cafe Free WiFi"));
        assert!(info.is_public());
    }

    #[test]
    fn returns_unknown_when_offline() {
        let info = classify_connected_networks(&[]);
        assert_eq!(info.category, NetworkProfileCategory::Unknown);
        assert_eq!(info.name, None);
    }
}
