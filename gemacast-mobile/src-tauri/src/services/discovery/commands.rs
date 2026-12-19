//! Thin Tauri command wrappers that delegate to pure service functions.
//!
//! Each `#[tauri::command]` handler extracts dependencies from
//! [`crate::state::AppState`] and delegates to [`super::service`].

use gemacast_core::domain::types::{ConnectionMode, DeviceId};
use tauri::State;

use crate::state::AppState;

use super::{DiscoveryListener, DiscoveryService};

#[tauri::command]
pub fn get_local_ip(state: State<'_, AppState>) -> Result<String, String> {
    DiscoveryService::new(state.network.as_ref(), state.platform.as_ref()).local_ip()
}

#[tauri::command]
pub fn get_network_identifier(state: State<'_, AppState>) -> Result<String, String> {
    DiscoveryService::new(state.network.as_ref(), state.platform.as_ref()).network_identifier()
}

#[tauri::command]
pub async fn start_listening_for_streamers(
    device_id: DeviceId,
    mode: ConnectionMode,
    state: State<'_, AppState>,
) -> Result<(), String> {
    if let Some(handle) = state.discovery_task.lock().await.take() {
        handle.abort();
    }

    let (presence_message_tx, presence_message_rx) = tokio::sync::mpsc::channel(8);

    // Spawn mDNS listener
    let mdns_tx = presence_message_tx.clone();
    tokio::spawn(async move {
        if let Err(e) = gemacast_core::discovery::MdnsListener::run(mdns_tx).await {
            tracing::warn!("mDNS listener failed or not available: {}", e);
        }
    });

    let listener = gemacast_core::network::PresenceListener::new(presence_message_tx)
        .await
        .map_err(|e| {
            let e_str = e.to_string();
            if e_str.contains("Address already in use")
                || e_str.contains("10048")
                || e_str.contains("98")
                || e_str.contains("WSAEADDRINUSE")
            {
                "Discovery port is already in use. Is Gemacast already running in the background?"
                    .to_string()
            } else {
                e_str
            }
        })?;

    let handle = DiscoveryListener::spawn(
        listener,
        presence_message_rx,
        state.notifier.clone(),
        device_id,
        mode,
        state.is_streaming.clone(),
    );
    *state.discovery_task.lock().await = Some(handle);
    Ok(())
}

#[tauri::command]
pub async fn stop_listening_for_streamers(state: State<'_, AppState>) -> Result<(), String> {
    if let Some(handle) = state.discovery_task.lock().await.take() {
        handle.abort();
    }
    Ok(())
}

#[tauri::command]
pub fn get_connection_status(
    state: State<'_, AppState>,
) -> Result<gemacast_core::domain::types::ConnectionModes, String> {
    DiscoveryService::new(state.network.as_ref(), state.platform.as_ref()).connection_status()
}

#[tauri::command]
pub fn get_network_state(state: State<'_, AppState>) -> Result<super::NetworkState, String> {
    DiscoveryService::new(state.network.as_ref(), state.platform.as_ref()).network_state()
}

#[tauri::command]
pub fn forget_pc_identity(pc_id: DeviceId, state: State<'_, AppState>) -> Result<(), String> {
    DiscoveryService::new(state.network.as_ref(), state.platform.as_ref())
        .forget_pc_identity(&pc_id)
}

#[tauri::command]
pub fn get_paired_pc_ids(state: State<'_, AppState>) -> Result<Vec<DeviceId>, String> {
    DiscoveryService::new(state.network.as_ref(), state.platform.as_ref()).paired_pc_ids()
}

#[tauri::command]
pub async fn scan_qr_code(
    #[allow(unused_variables)] app: tauri::AppHandle,
) -> Result<Option<String>, String> {
    #[cfg(target_os = "android")]
    {
        use std::time::{Duration, Instant};

        let start_app = app.clone();
        tokio::task::spawn_blocking(move || super::native::call_native_start_qr_scan(&start_app))
            .await
            .map_err(|e| format!("QR scan task failed: {e}"))??;

        let deadline = Instant::now() + Duration::from_secs(120);
        loop {
            tokio::time::sleep(Duration::from_millis(150)).await;
            let poll_app = app.clone();
            let status = tokio::task::spawn_blocking(move || {
                super::native::call_native_poll_qr_scan_result(&poll_app)
            })
            .await
            .map_err(|e| format!("QR scan poll task failed: {e}"))??;

            if status == "PENDING" {
                if Instant::now() >= deadline {
                    let cancel_app = app.clone();
                    let _ = tokio::task::spawn_blocking(move || {
                        super::native::call_native_cancel_qr_scan(&cancel_app)
                    })
                    .await;
                    return Ok(None);
                }
                continue;
            }
            if status == "CANCELLED" || status == "IDLE" {
                return Ok(None);
            }
            if let Some(payload) = status.strip_prefix("RESULT:") {
                return Ok(Some(payload.to_string()));
            }
            return Err(format!("Unexpected QR scan status: {status}"));
        }
    }

    #[cfg(not(target_os = "android"))]
    {
        Err("QR code scanning is only supported on Android".to_string())
    }
}

#[tauri::command]
pub async fn set_system_bars_theme(
    #[allow(unused_variables)] app: tauri::AppHandle,
    #[allow(unused_variables)] dark: bool,
) -> Result<(), String> {
    #[cfg(target_os = "android")]
    {
        super::native::call_native_set_system_bars_theme(&app, dark)
    }

    #[cfg(not(target_os = "android"))]
    {
        Ok(())
    }
}
