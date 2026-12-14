---
description: Mandatory architecture guardrails and locked invariants for UsikaDesu/gemacast-revived.
---

# Agent Guardrails (`gemacast-revived`)

Before modifying any code in this repository, read [KMS.md](KMS.md) and [CLAUDE.md](CLAUDE.md) completely.

## Non-Negotiable Rules (Never Violate)

1. **Native PC GUI Only:** Keep `gemacast-pc` as a single native Rust desktop app (`eframe`/`egui`) with system tray and minimize-to-tray on close. Never revert to browser wrappers, Electron, or Python scripts. Preserve `TextWrapMode::Extend` on buttons and the full-width PC output routing bar in `gemacast-pc/src/ui.rs`.
2. **Bidirectional WSS Sync & Anti-Echo:**
   - Preserve `#[serde(rename_all = "camelCase")]` on `OutputDeviceInfo`, `SyncedPhoneSettings`, and `SyncedPcSettings`, plus `deserialize_double_option` on `SyncedPhoneSettings.bitrate` (keeps `"bitrate": null` = Raw PCM distinct from omitted).
   - Never echo `sync_phone_settings`, `/change-source`, or `/change-bitrate` inside `SettingsController.applyRemotePhoneSettings`.
   - Keep `pending_phone_settings` queueing in `gemacast-mobile/src-tauri/src/services/audio/service.rs`.
   - Keep Gain synchronized in `-24.0..=12.0 dB` on both PC and mobile (`dragDb ?? settings.gainDb` in `GainSlider.tsx`, throttled + release-flushed slider in `gemacast-pc/src/ui.rs`).
3. **PC Output Routing Safety:**
   - Always preserve automatic restoration of Windows mute state and default playback device (`AutoMuteManager::restore_on_shutdown` and `Drop`).
   - Do not alter the Windows `IPolicyConfig` COM GUIDs/vtable slot 13 in `gemacast-core/src/adapters/output_volume/wasapi_endpoint.rs` or remove `read_ignoring_mute()`.
   - Preserve `pc_output_mode_user_configured` and signed virtual driver flow (VB-CABLE via `vbcable.rs`); never introduce unsigned kernel drivers requiring Test Signing Mode.
4. **Volume Mixer Parity (PC & Mobile):** Default audio process lists on both PC and Android must show only `hasAudioSession === true` apps and always hide `gemacast-pc`, keeping an optional "All" toggle.
5. **Android Build & Device Constraints:**
   - Never delete `gemacast-mobile/src-tauri/gen/android/` or `gemacast-mobile/src-tauri/gen/android/buildSrc/settings.gradle.kts` (`mavenCentral()` is required for `kotlin-stdlib:2.0.21`).
   - Keep self-signed sideload fallback working in `.github/workflows/build-android-apk.yml`.
   - Always guard Exclusive Mode changes behind `state.exclusiveSupported` (e.g., POCO F4 reports unsupported).
6. **Git Safety:** Never push to `upstream` (`no_push`). Run `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, mobile `typecheck`/`lint`/`bun test`, and `git diff --check` before committing.
