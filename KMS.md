# Gemacast Revived — Knowledge Management System (KMS) & AI Guardrails

Dokumen ini adalah sumber kebenaran (*single source of truth*) mengenai tatanan arsitektur, kontrak protokol, dan **batasan yang tidak boleh disentuh atau dirusak oleh AI coding agent** pada repository fork `UsikaDesu/gemacast-revived`.

Baca dokumen ini bersama [CLAUDE.md](CLAUDE.md) dan [ARCHITECTURE.md](ARCHITECTURE.md) sebelum melakukan perubahan apa pun.

---

## 1. Status Arsitektur Terkunci (`gemacast-revived`)

Tatanan berikut sudah berjalan, teruji, dan **wajib dipertahankan** pada seluruh perubahan di masa depan:

1. **Aplikasi PC Native Rust (`gemacast-pc`)**: GUI desktop audio utility terintegrasi langsung di dalam `gemacast-pc.exe` memakai `eframe`/`egui` (`theme.rs` + `ui.rs`, layout left-sidebar dengan surface elevation Mode Gelap default `#111215` & Mode Terang, integrasi system tray, serta *minimize-to-tray* saat tombol tutup `X` diklik).
2. **Volume PC Real-Time & Volume Mixer Parity**:
   - Volume master PC dibaca real-time tiap 150 ms (`volume_watcher.rs`) untuk memperbarui tampilan PC dan menyinkronkan ke HP.
   - Daftar aplikasi audio di PC dan HP secara default hanya menampilkan proses dengan sesi audio aktif (`has_audio_session == true`) dan selalu menyembunyikan proses `gemacast-pc` sendiri, dengan toggle opsional *"Semua proses"* / *"All"*.
3. **Routing Output PC Otomatis (3 Mode) + VB-CABLE 1-Klik**:
   - Mode `normal`, `mute_hardware`, dan `switch_output_device` (memakai Windows `IPolicyConfig::SetDefaultEndpoint`).
   - Installer 1-klik VB-CABLE resmi yang bertanda tangan Microsoft + deteksi dan auto-switch otomatis saat HP tersambung, serta **auto-restore** wajib ke perangkat fisik/status mute semula saat disconnect, stop stream, atau keluar aplikasi.
4. **Sinkronisasi Pengaturan 2 Arah Real-Time (PC <-> HP)**:
   - Seluruh pengaturan bersama (Sumber Audio, Bitrate, Buffer Preset, Audio Gain `-24..+12 dB`, Match Volume With PC, Exclusive Mode, serta PC Output Mode & Target Device) sinkron dua arah lewat kanal WSS terenkripsi tanpa echo-loop.
5. **Build APK & Rilis Mandiri di GitHub Actions**:
   - Workflow `.github/workflows/build-android-apk.yml` membangun APK dev pada setiap push ke `main` (tetap mendukung fallback self-signed dev bila secrets kosong).
   - Workflow `.github/workflows/release.yml` membangun dan mempublikasikan rilis resmi **Windows + Android** (`.msi`, portable `.zip`, signed ARM64 & Universal `.apk`, `updater.json`, dan `SHA256SUMS.txt`) pada tag `v*` dengan package ID fork `com.usikadesu.gemacast` dan wajib memakai persistent Android keystore di GitHub Secrets.

---

## 2. Batasan Mutlak (DO NOT TOUCH / DO NOT BREAK)

### A. GUI & Binary PC (`gemacast-pc`)
- **JANGAN** mengganti atau memecah GUI desktop native `eframe`/`egui` kembali menjadi aplikasi berbasis browser/webview (Edge `--app`, Chrome, Electron, local web server) maupun wrapper Python/PyInstaller.
- **JANGAN** mengubah perilaku tombol tutup jendela (`X`): menutup jendela harus menyembunyikan ke system tray, sedangkan keluar penuh hanya lewat tombol *Keluar Aplikasi (Quit)* atau menu tray *Quit*.
- **JANGAN** menghapus `.wrap_mode(egui::TextWrapMode::Extend)` pada `secondary_button_enabled` di `gemacast-pc/src/ui.rs`, dan **JANGAN** membungkus tombol di dalam `ui.add_enabled_ui(...)` di dalam `horizontal_wrapped` atau memindah baris `render_output_routing_controls` ke kolom sempit (penyebab teks tombol terpotong vertikal).
- **JANGAN** mengaktifkan kembali `style.interaction.selectable_labels = true` di `apply_theme` (`gemacast-pc/src/theme.rs`); biarkan `false` agar kursor mouse tetap panah desktop native (bukan I-beam seperti halaman web), sementara aksi salin disediakan lewat tombol `Salin`.
- **JANGAN** menghapus dukungan bundled ADB (`adb.exe`, `AdbWinApi.dll`, `AdbWinUsbApi.dll`) di samping `gemacast-pc.exe`.

### B. Protokol Sinkronisasi 2 Arah & Anti Echo-Loop (`gemacast-core`, `gemacast-pc`, `gemacast-mobile`)
- **JANGAN** menghapus atau mengubah custom deserializer `deserialize_double_option` pada `SyncedPhoneSettings.bitrate` di `gemacast-core/src/control/types.rs`. Tanpa ini, `"bitrate": null` (Uncompressed PCM) akan tertukar dengan field tidak dikirim (`None`).
- **JANGAN** menghapus `#[serde(rename_all = "camelCase")]` pada `OutputDeviceInfo`, `SyncedPhoneSettings`, dan `SyncedPcSettings` (`isDefault`, `outputMode`, `targetDeviceId`, `mutedByApp`, `switchedToDeviceName`, `outputDevices`, `bufferPreset`, `gainDb`, `matchPcVolume`, `exclusiveMode`).
- **JANGAN** memanggil `tauriBridge.syncPhoneSettings`, `changeAudioSource`, atau `changeAudioBitrate` di dalam `SettingsController.applyRemotePhoneSettings()` (`gemacast-mobile/src/controllers/settings-controller.ts`). Fungsi tersebut wajib hanya menerapkan perubahan secara lokal agar tidak terjadi **echo loop tak terbatas** antara PC dan HP.
- **JANGAN** menghapus antrean `pending_phone_settings` di `AudioService` (`gemacast-mobile/src-tauri/src/services/audio/service.rs`). Antrean ini mencegah *race condition* saat `pushCurrentSettingsToPc()` berjalan sebelum handshake WSS selesai.
- **JANGAN** mengganti `GainSlider.tsx` kembali ke pola `useState(settings.gainDb)` statis yang tidak membaca perubahan store dari PC. Pertahankan pola `dragDb ?? settings.gainDb`, rentang sinkron **`-24.0..=12.0 dB`** di PC dan HP, serta throttle 60 ms + flush wajib saat slider dilepas di `gemacast-pc/src/ui.rs`.

### C. Output Routing PC, WASAPI `IPolicyConfig`, & Driver Virtual
- **JANGAN** menghapus atau melemahkan pemulihan otomatis (`AutoMuteManager::restore_on_shutdown` dan `impl Drop for AutoMuteManager` di `gemacast-pc/src/auto_mute.rs`). Jika Gemacast berhenti atau crash/tutup, perangkat output default Windows dan status mute **harus selalu kembali** ke kondisi sebelum streaming.
- **JANGAN** mengubah konstanta COM Windows `IPolicyConfig` di `gemacast-core/src/adapters/output_volume/wasapi_endpoint.rs`:
  - `CLSID_POLICY_CONFIG_CLIENT = {870af99c-171d-4f9e-af0d-e63df40c2bc9}`
  - `IID_IPOLICY_CONFIG = {f8679f50-850a-41cf-9c72-430f290290c8}`
  - Vtable slot `13` (`SetDefaultEndpoint`) untuk `eConsole`, `eMultimedia`, `eCommunications`.
- **JANGAN** menghapus `OutputVolumeReader::read_ignoring_mute()` saat mode `MuteHardware` aktif (dibutuhkan agar HP tetap menerima level volume asli Windows walau speaker PC sedang di-mute).
- **JANGAN** menghapus flag `pc_output_mode_user_configured` di `gemacast-pc/src/config.rs` agar deteksi otomatis perangkat virtual tidak menimpa pilihan manual pengguna.
- **JANGAN** memperkenalkan driver kernel `.sys` buatan sendiri yang tidak bertanda tangan WHQL/Microsoft (memaksa Windows Test Signing Mode / mematikan Secure Boot). Gunakan driver virtual resmi bertanda tangan seperti **VB-CABLE** lewat `gemacast-pc/src/vbcable.rs`.

### D. Penyaringan Daftar Aplikasi Audio (PC & HP)
- **JANGAN** mengembalikan tampilan default daftar proses di PC (`visible_audio_processes` di `gemacast-pc/src/ui.rs`) maupun di HP (`ProcessSelect.tsx`) menjadi seluruh proses sistem Windows tanpa filter.
- **JANGAN** mengizinkan proses `gemacast-pc` / `gemacast-pc.exe` muncul di daftar pilihan sumber audio (mencegah *audio feedback loop* menangkap dirinya sendiri).
- Wajib pertahankan tombol toggle opsional *"Semua proses"* (PC) / *"All"* (HP) dan dukungan pencarian lintas proses di kotak search HP.

### E. Android Build, Gradle, & Keterbatasan Perangkat Fisik
- **JANGAN** menghapus atau menimpa ulang seluruh folder `gemacast-mobile/src-tauri/gen/android/` (berisi kode Kotlin tulisan tangan).
- **JANGAN** menghapus `gemacast-mobile/src-tauri/gen/android/buildSrc/settings.gradle.kts`. File ini wajib mencantumkan `mavenCentral()` dalam `pluginManagement.repositories` agar Gradle tidak gagal mencari `org.jetbrains.kotlin:kotlin-stdlib:2.0.21` di `plugins.gradle.org`.
- **JANGAN** mengubah `.github/workflows/build-android-apk.yml` agar wajib membutuhkan secrets upstream (`ANDROID_KEYSTORE_*` / `RELEASE_BOT_*`). Fallback self-signed keystore untuk sideloading wajib selalu berfungsi.
- **JANGAN** memaksa `Exclusive Mode` pada perangkat yang melaporkan `exclusiveSupported == false` (contoh nyata: **POCO F4 / MIUI / HyperOS** melaporkan *"Not supported on this device"* dari Oboe/AAudio HAL). `applyRemotePhoneSettings` wajib tetap memeriksa `state.exclusiveSupported` sebelum memanggil `restartSession`.

### F. Git, Remote, & Kebersihan Repository
- **JANGAN** pernah mengubah `upstream` (`apirJS/gemacast`) agar bisa di-push; biarkan `no_push`. Semua push hanya ke `origin` (`https://github.com/UsikaDesu/gemacast-revived.git`).
- **JANGAN** meng-commit folder prototipe sementara, `node_modules/`, binary hasil build (`target/`), keystore privat, atau file log lokal.
- **JANGAN** mengubah Android `applicationId` (`com.usikadesu.gemacast`) atau MSI `UpgradeCode` (`1CA62685-7DA2-4BA9-8EB1-4E254D016EEC`) setelah `v0.7.0` dirilis ke publik karena akan memutus kompatibilitas upgrade pengguna.

---

## 3. Peta File Kritis & Kepemilikan Fitur

| Fitur / Domain | File Kritis yang Harus Disinkronkan Bersama |
| --- | --- |
| Wire protocol & WSS sync | `gemacast-core/src/control/types.rs`, `commands.rs`, `ws.rs`, `ws_client.rs`, `ws_session.rs` |
| OS volume, mute, & switch output (Windows) | `gemacast-core/src/ports/output_volume.rs`, `gemacast-core/src/adapters/output_volume/mod.rs`, `wasapi_endpoint.rs` |
| PC auto-mute, auto-switch, & virtual output | `gemacast-pc/src/auto_mute.rs`, `vbcable.rs`, `config.rs`, `background.rs`, `tasks/volume_watcher.rs` |
| PC desktop GUI & event bridge | `gemacast-pc/src/theme.rs`, `ui.rs`, `app.rs`, `events.rs`, `traits/tray_notifier.rs`, `adapters/tray.rs`, `tasks/command_handler.rs`, `tasks/control_dispatcher.rs` |
| Mobile Rust Tauri backend sync | `gemacast-mobile/src-tauri/src/services/audio/service.rs`, `commands.rs`, `lib.rs`, `traits/frontend_notifier.rs`, `adapters/frontend_notifier.rs`, `testing.rs` |
| Mobile React store, controller, & UI | `gemacast-mobile/src/core/types.ts`, `tauri-bridge.ts`, `stores/app-store.ts`, `controllers/settings-controller.ts`, `connection-controller.ts`, `app-events-controller.ts`, `components/settings/GainSlider.tsx`, `PcOutputControl.tsx`, `SettingsDrawer.tsx`, `components/streamers/ProcessSelect.tsx` |
| Android Gradle & APK CI | `gemacast-mobile/src-tauri/gen/android/buildSrc/settings.gradle.kts`, `.github/workflows/build-android-apk.yml` |

---

## 4. Checklist Validasi Wajib Sebelum Commit & Push

Setiap AI agent yang mengubah kode wajib menjalankan pemeriksaan relevan berikut sebelum commit/push:

1. **Rust (seluruh workspace):**
   - `cargo fmt --check`
   - `cargo clippy --workspace --all-targets -- -D warnings`
   - `cargo test --workspace`
2. **Frontend Android (`gemacast-mobile/`):**
   - `bunx prettier --check --end-of-line auto <file-yang-diubah>`
   - `bun run typecheck`
   - `bun run lint`
   - `bun test`
3. **Build PC (jika mengubah `gemacast-core` atau `gemacast-pc`):**
   - Hentikan proses `gemacast-pc` yang sedang berjalan terlebih dahulu agar binary tidak terkunci di Windows.
   - `cargo build --release -p gemacast-pc`
4. **Kebersihan Git:**
   - `git diff --check`
   - Laporkan secara jujur platform yang tidak diuji secara langsung (misalnya Linux, macOS, atau instalasi APK di perangkat fisik).
