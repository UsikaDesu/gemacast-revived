<div align="center">

# <img src="assets/logo_transparent.svg" height="56" alt="Gemacast logo" valign="middle" /> Gemacast Revived

[![Release](https://github.com/UsikaDesu/gemacast-revived/actions/workflows/release.yml/badge.svg)](https://github.com/UsikaDesu/gemacast-revived/releases)
[![Build Android APK](https://github.com/UsikaDesu/gemacast-revived/actions/workflows/build-android-apk.yml/badge.svg)](https://github.com/UsikaDesu/gemacast-revived/actions/workflows/build-android-apk.yml)
[![License](https://img.shields.io/github/license/UsikaDesu/gemacast-revived)](LICENSE)
[![Upstream](https://img.shields.io/badge/fork%20of-apirJS%2Fgemacast-blue)](https://github.com/apirJS/gemacast)

PC-to-Android low-latency audio streaming over Wi-Fi, USB tethering, or ADB.

[Releases (Windows & Android)](https://github.com/UsikaDesu/gemacast-revived/releases) ·
[Changelog](CHANGELOG.md) ·
[Architecture](ARCHITECTURE.md) · [KMS & Guardrails](KMS.md) ·
[Contributing](CONTRIBUTING.md) · [Original Project](https://github.com/apirJS/gemacast)

</div>

**Gemacast Revived** is an actively maintained fork of [Gemacast](https://github.com/apirJS/gemacast), originally created by **Echa Apriliyanto ([apirJS](https://github.com/apirJS))**.

The PC application captures system or per-application audio and streams it to one or more Android phones. Each connected phone can use independent source, bitrate, gain, and playback-buffer settings, while phones selecting the same source share capture with separate encoders.

## What's New in Gemacast Revived

Building on the original Gemacast architecture, this fork adds:

- **Native Desktop Audio Utility UI (`gemacast-pc`)**: Full desktop control panel compiled directly into `gemacast-pc.exe` using Rust (`eframe`/`egui`), featuring a left navigation sidebar, dark and light themes, live connected phone cards with buffer/jitter/RTT telemetry, network/port diagnostics, double-click tray restore, and minimize-to-tray behavior.
- **QR Code Quick Connect & Smarter Device Discovery**:
  - Instant QR pairing generated in `gemacast-pc` and scanned in Android via Google Code Scanner (with auto-zoom) and ZXing fallback.
  - Discovery list cleanly separates **Known Devices** (previously paired PCs matched by permanent cryptographic PC ID) from **Unknown Devices**, while Auto Reconnect only triggers when an active in-session stream drops unexpectedly.
- **Windows Public Wi-Fi Guard**:
  - Detects active Windows network profiles (`Public` / `Private` / `Domain`) and automatically pauses unencrypted Wi-Fi LAN broadcasting on Public networks until explicitly approved, while keeping USB ADB loopback active and safe.
- **Automatic PC Audio Output Routing (3 Modes) + Hardened 1-Click VB-CABLE**:
  - **Normal**: Keep PC audio playing locally while streaming.
  - **Mute Hardware**: Automatically mute PC hardware speakers while a phone is connected.
  - **Switch to Virtual Output**: Automatically switches the Windows default audio endpoint via WASAPI (`IPolicyConfig`) to a virtual output device (such as **VB-CABLE**) so local speakers stay silent even when adjusting PC volume, with guaranteed automatic restoration when streaming stops, updates install, or the app exits.
  - Includes a built-in **1-click installer** for the official VB-CABLE virtual audio driver with Authenticode signature verification before UAC elevation.
- **Windows Volume Mixer Parity & Real-Time PC Volume**:
  - Live PC master volume monitoring (150 ms polling) synced to both the PC UI and connected Android devices.
  - Default application audio list on both PC and Android is filtered to active audio sessions matching Windows Volume Mixer (automatically excluding `gemacast-pc` to prevent feedback loops), with an optional toggle to show all processes.
- **Real-Time Bidirectional Settings Sync (PC <-> Android)**:
  - Audio Source, Bitrate (Opus / Raw PCM), Buffer Preset, Audio Gain (`-24 dB` to `+12 dB`), Match Volume With PC, Exclusive Mode (safely guarded per device capability), and PC Output Mode / Target Device stay synchronized in real time over encrypted WSS.
- **Self-Contained Fork Releases & Package Isolation**:
  - Uses dedicated Android package ID (`com.usikadesu.gemacast`) and isolated Windows MSI installer (`Gemacast Revived`) so it can coexist cleanly with upstream Gemacast, with automated Windows + Android GitHub Releases and in-app `updater.json` support.

## Platforms

| Platform | Status in `v0.7.0` | Audio implementation |
| --- | --- | --- |
| Windows 10/11 (x64) | **Officially supported & tested** | WASAPI desktop and per-process capture, automatic output routing (`IPolicyConfig`), native desktop UI; cpal fallback |
| Android 8.0+ (API 26) | **Officially supported & tested** | Native playback through Oboe (`com.usikadesu.gemacast`) |
| Linux / macOS | *Inherited from upstream — untested in this fork* | PipeWire / ScreenCaptureKit / cpal (no prebuilt release binaries in v0.7.0) |

## Getting Started & Downloads

### Prebuilt Releases (Recommended — Windows & Android)

Download the latest release from [GitHub Releases](https://github.com/UsikaDesu/gemacast-revived/releases):

- **Windows:** Install `gemacast-pc-x86_64-pc-windows-msvc.msi` (recommended; enables in-app auto-updates) or extract the portable `gemacast-pc-x86_64-pc-windows-msvc.zip`.
- **Android:** Install `gemacast-mobile-arm64.apk` (recommended for most modern phones) or `gemacast-mobile-universal.apk`.

Development snapshot APKs are also built on every `main` push by [Build Android APK](https://github.com/UsikaDesu/gemacast-revived/actions/workflows/build-android-apk.yml).

### Building the PC App from Source (Windows)

Requirements: Rust toolchain (see [`rust-toolchain.toml`](rust-toolchain.toml)), Visual Studio 2022 Build Tools (*Desktop development with C++* + CMake).

```bash
git clone https://github.com/UsikaDesu/gemacast-revived.git
cd gemacast-revived
cargo build --release -p gemacast-pc
```

The native executable is built at `target/release/gemacast-pc.exe`. For bundled ADB support, keep `adb.exe`, `AdbWinApi.dll`, and `AdbWinUsbApi.dll` alongside the executable (or have `adb` available in `PATH`).

For Linux, macOS, and Android local build instructions, see [CONTRIBUTING.md](CONTRIBUTING.md).

## Connection

1. Start **Gemacast PC** and the **Gemacast Android** app.
2. Choose a connection mode from the table below and select your PC on the phone.
3. During initial pairing, compare the six-digit code on both devices and approve.
4. Select desktop audio or a specific application and start playback.

| Mode | Setup | Transport |
| --- | --- | --- |
| Wi-Fi | Connect both devices to the same reachable LAN | UDP audio; HTTPS/WSS control |
| USB tethering | Connect USB and enable Android USB tethering | Same protocol as Wi-Fi over the tethered interface |
| ADB | Enable USB debugging, connect USB, and approve the computer | TCP connections through automatic `adb reverse` |

LAN discovery can be blocked by client isolation, guest networks, VPN routing, or firewall rules. ADB discovery uses the forwarded connection.

## Audio

All sources are converted to 48 kHz stereo. Each 10 ms frame contains 480 samples per channel, or 960 interleaved samples.

| Format | Encoding | Audio payload rate |
| --- | --- | --- |
| Opus | LowDelay/CELT | 6–512 kbit/s |
| PCM | Native-endian `f32` stereo | 3.072 Mbit/s, excluding transport overhead |

Playback provides adaptive and fixed jitter-buffer presets, gain control (`-24 dB` to `+12 dB`), optional PC-volume matching, and automatic reconnection. Each phone buffers independently; playback is not synchronized across phones.

The displayed RTT and buffer depth do not measure capture-to-speaker latency. Capture, encoding, network transport, decoding, and output buffers also contribute to that delay.

## Authentication and Privacy

- Control uses TLS and P-256 device authentication. Pairing compares a six-digit code; approved PC identities are stored on the phone.
- Session tokens are memory-only and rotate on connection. A changed PC certificate requires forgetting its stored identity before pairing again.
- UDP audio is neither encrypted nor authenticated. LAN streaming therefore requires a trusted network.
- An authenticated phone can request the PC process list and synchronize playback/output settings with the PC.
- ADB audio passes through the approved debugging connection and has no separate audio encryption.

## Network Ports

| Port | Protocol | Use |
| --- | --- | --- |
| 23555 | UDP | LAN discovery and probes |
| 23556 | UDP | Audio received by the phone |
| 23559 | TCP | HTTPS/WSS control received by the PC |

The PC sends audio from an ephemeral UDP port. The phone returns heartbeat and RTT traffic to that sender port. Firewalls must allow the audio flow and replies. ADB forwards TCP 23557 (audio), 23558 (discovery), and 23559 (control); it needs no LAN firewall rule.

The Linux [firewalld service](linux/gemacast.firewalld.xml) includes UDP 23555–23556 and TCP 23559. Equivalent UFW rules:

```bash
sudo ufw allow 23555,23556/udp
sudo ufw allow 23559/tcp
```

## Documentation

| Document | Content |
| --- | --- |
| [KMS & Guardrails](KMS.md) | Locked architecture invariants and development boundaries for `gemacast-revived` |
| [Architecture](ARCHITECTURE.md) | Components, session lifecycle, transport, and packet formats |
| [Contributing](CONTRIBUTING.md) | Setup, builds, checks, diagnostics, and issue/PR contents |
| [Development constraints](CLAUDE.md) | Repository-specific coding constraints |
| [Website](web/README.md) | Vue source map and commands |
| [Containers](docker/README.md) | Linux and Android check environments |

## Credits & Attribution

- **Original Author & Creator:** **Echa Apriliyanto ([apirJS](https://github.com/apirJS))** — creator of the original [apirJS/gemacast](https://github.com/apirJS/gemacast) project, core audio streaming engine, protocol design, and Android Oboe client.
- **Fork Maintainer (`gemacast-revived`):** **[UsikaDesu](https://github.com/UsikaDesu)** — native Rust desktop utility UI, Windows Volume Mixer parity, automatic virtual output routing with VB-CABLE integration, bidirectional real-time settings sync, and fork Android APK CI.

## License

[GPL-3.0-or-later](LICENSE). All modifications in this fork remain licensed under GPL-3.0-or-later in accordance with the original project license. Third-party dependencies are listed in [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).
