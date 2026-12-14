//! One-click downloader and elevated installer for VB-Audio Virtual Cable (VB-CABLE) on Windows.
//!
//! VB-CABLE provides a Microsoft-signed kernel virtual playback endpoint
//! (`CABLE Input (VB-Audio Virtual Cable)`) so Gemacast can switch Windows'
//! default output away from physical speakers while streaming without requiring
//! Windows Test Signing Mode.

use std::path::{Path, PathBuf};

/// Official VB-Audio VB-CABLE driver pack download URLs (newest first).
pub const VBCABLE_DOWNLOAD_URLS: &[&str] = &[
    "https://download.vb-audio.com/Download_CABLE/VBCABLE_Driver_Pack46.zip",
    "https://download.vb-audio.com/Download_CABLE/VBCABLE_Driver_Pack45.zip",
];

#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Locate the appropriate VB-CABLE setup executable inside an extracted directory.
pub fn find_setup_executable(dir: &Path) -> Option<PathBuf> {
    let candidates = if cfg!(target_pointer_width = "64") {
        ["VBCABLE_Setup_x64.exe", "VBCABLE_Setup.exe"]
    } else {
        ["VBCABLE_Setup.exe", "VBCABLE_Setup_x64.exe"]
    };

    for name in candidates {
        let direct = dir.join(name);
        if direct.is_file() {
            return Some(direct);
        }
    }

    // Fallback: search one level of subdirectories in case the archive wraps files in a folder.
    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                for name in candidates {
                    let nested = path.join(name);
                    if nested.is_file() {
                        return Some(nested);
                    }
                }
            }
        }
    }

    None
}

/// Download, extract, and run the official VB-CABLE installer with Administrator elevation.
#[cfg(target_os = "windows")]
pub async fn install_vbcable() -> Result<(), String> {
    let work_dir = std::env::temp_dir().join("gemacast-vbcable");
    let zip_path = work_dir.join("VBCABLE_Driver_Pack.zip");
    let extract_dir = work_dir.join("extracted");

    let _ = std::fs::remove_dir_all(&extract_dir);
    std::fs::create_dir_all(&extract_dir)
        .map_err(|e| format!("Gagal membuat folder sementara: {e}"))?;

    // 1. Download official VB-CABLE ZIP.
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(60))
        .user_agent(format!("Gemacast/{}", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|e| format!("Gagal menyiapkan HTTP client: {e}"))?;

    let mut downloaded_bytes = None;
    let mut last_error = String::new();
    for url in VBCABLE_DOWNLOAD_URLS {
        match client.get(*url).send().await {
            Ok(resp) if resp.status().is_success() => match resp.bytes().await {
                Ok(bytes) if bytes.len() > 100_000 => {
                    downloaded_bytes = Some(bytes);
                    break;
                }
                Ok(_) => {
                    last_error = format!("File dari {url} terlalu kecil atau tidak valid");
                }
                Err(err) => {
                    last_error = format!("Gagal membaca unduhan dari {url}: {err}");
                }
            },
            Ok(resp) => {
                last_error = format!("Server mengembalikan status {} untuk {url}", resp.status());
            }
            Err(err) => {
                last_error = format!("Gagal mengunduh dari {url}: {err}");
            }
        }
    }

    let bytes = downloaded_bytes.ok_or_else(|| {
        if last_error.is_empty() {
            "Gagal mengunduh paket VB-CABLE.".to_string()
        } else {
            last_error
        }
    })?;

    std::fs::write(&zip_path, &bytes)
        .map_err(|e| format!("Gagal menyimpan paket VB-CABLE: {e}"))?;

    // 2. Extract archive using built-in Windows PowerShell (no console flash).
    let zip_escaped = escape_ps_single_quoted(&zip_path.to_string_lossy());
    let dest_escaped = escape_ps_single_quoted(&extract_dir.to_string_lossy());
    let extract_cmd = format!(
        "Expand-Archive -LiteralPath '{zip_escaped}' -DestinationPath '{dest_escaped}' -Force"
    );

    let extract_output = tokio::process::Command::new("powershell.exe")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-WindowStyle",
            "Hidden",
            "-Command",
            &extract_cmd,
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .await
        .map_err(|e| format!("Gagal menjalankan PowerShell untuk ekstrak VB-CABLE: {e}"))?;

    if !extract_output.status.success() {
        let stderr = String::from_utf8_lossy(&extract_output.stderr);
        return Err(format!(
            "Gagal mengekstrak paket VB-CABLE: {}",
            stderr.trim()
        ));
    }

    let setup_exe = find_setup_executable(&extract_dir)
        .ok_or_else(|| "File VBCABLE_Setup_x64.exe tidak ditemukan di dalam arsip.".to_string())?;
    let setup_dir = setup_exe
        .parent()
        .unwrap_or(extract_dir.as_path())
        .to_path_buf();

    // 3. Run the official signed installer elevated via UAC (`-i -h` installs silently).
    let exe_escaped = escape_ps_single_quoted(&setup_exe.to_string_lossy());
    let wd_escaped = escape_ps_single_quoted(&setup_dir.to_string_lossy());
    let install_cmd = format!(
        "$p = Start-Process -FilePath '{exe_escaped}' -WorkingDirectory '{wd_escaped}' -ArgumentList '-i','-h' -Verb RunAs -Wait -PassThru; exit $p.ExitCode"
    );

    let install_output = tokio::process::Command::new("powershell.exe")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-WindowStyle",
            "Hidden",
            "-Command",
            &install_cmd,
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .await
        .map_err(|e| format!("Gagal meluncurkan installer VB-CABLE: {e}"))?;

    if !install_output.status.success() {
        let stderr = String::from_utf8_lossy(&install_output.stderr);
        let lower = stderr.to_lowercase();
        if lower.contains("canceled") || lower.contains("cancelled") || lower.contains("1223") {
            return Err(
                "Pemasangan VB-CABLE dibatalkan pada dialog izin Administrator (UAC).".into(),
            );
        }
        return Err(format!(
            "Installer VB-CABLE gagal (kode {:?}): {}",
            install_output.status.code(),
            stderr.trim()
        ));
    }

    Ok(())
}

#[cfg(not(target_os = "windows"))]
pub async fn install_vbcable() -> Result<(), String> {
    Err("Pemasangan otomatis VB-CABLE hanya tersedia di Windows.".to_string())
}

#[cfg(any(target_os = "windows", test))]
fn escape_ps_single_quoted(value: &str) -> String {
    value.replace('\'', "''")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escape_ps_single_quoted_doubles_single_quotes() {
        assert_eq!(
            escape_ps_single_quoted("C:\\Users\\O'Brien\\temp"),
            "C:\\Users\\O''Brien\\temp"
        );
    }

    #[test]
    fn find_setup_executable_locates_x64_binary() {
        let dir =
            std::env::temp_dir().join(format!("gemacast-vbcable-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let exe = dir.join("VBCABLE_Setup_x64.exe");
        std::fs::write(&exe, b"stub").unwrap();

        let found = find_setup_executable(&dir);
        assert_eq!(found.as_deref(), Some(exe.as_path()));

        let _ = std::fs::remove_dir_all(&dir);
    }
}
