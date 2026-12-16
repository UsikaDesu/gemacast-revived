//! One-click downloader and elevated installer for VB-Audio Virtual Cable (VB-CABLE) on Windows.
//!
//! VB-CABLE provides a Microsoft-signed kernel virtual playback endpoint
//! (`CABLE Input (VB-Audio Virtual Cable)`) so Gemacast can switch Windows'
//! default output away from physical speakers while streaming without requiring
//! Windows Test Signing Mode.

use std::path::{Path, PathBuf};
#[cfg(any(target_os = "windows", test))]
use std::sync::atomic::{AtomicU64, Ordering};
#[cfg(any(target_os = "windows", test))]
use std::time::{SystemTime, UNIX_EPOCH};

/// Official VB-Audio VB-CABLE driver pack download URLs (newest first).
pub const VBCABLE_DOWNLOAD_URLS: &[&str] = &[
    "https://download.vb-audio.com/Download_CABLE/VBCABLE_Driver_Pack46.zip",
    "https://download.vb-audio.com/Download_CABLE/VBCABLE_Driver_Pack45.zip",
];

#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[cfg(any(target_os = "windows", test))]
const EXIT_AUTHENTICODE_INVALID: i32 = 20;
#[cfg(any(target_os = "windows", test))]
const EXIT_AUTHENTICODE_UNEXPECTED_SIGNER: i32 = 21;
#[cfg(any(target_os = "windows", test))]
const EXIT_UAC_CANCELLED: i32 = 1223;

#[cfg(any(target_os = "windows", test))]
static WORK_DIR_SEQ: AtomicU64 = AtomicU64::new(0);

/// RAII staging directory removed automatically when installation finishes or aborts.
#[cfg(any(target_os = "windows", test))]
struct TempDirGuard {
    path: PathBuf,
}

#[cfg(any(target_os = "windows", test))]
impl TempDirGuard {
    fn create_unique(prefix: &str) -> std::io::Result<Self> {
        let base = std::env::temp_dir();
        let pid = std::process::id();
        for _ in 0..16 {
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0);
            let seq = WORK_DIR_SEQ.fetch_add(1, Ordering::Relaxed);
            let candidate = base.join(format!("{prefix}-{pid}-{nanos}-{seq}"));
            match std::fs::create_dir(&candidate) {
                Ok(()) => return Ok(Self { path: candidate }),
                Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(err) => return Err(err),
            }
        }
        Err(std::io::Error::new(
            std::io::ErrorKind::AlreadyExists,
            "Failed to allocate unique temporary staging directory",
        ))
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

#[cfg(any(target_os = "windows", test))]
impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

#[cfg(any(target_os = "windows", test))]
fn windows_powershell_path() -> PathBuf {
    let system_root = std::env::var_os("SystemRoot")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
    system_root
        .join("System32")
        .join("WindowsPowerShell")
        .join("v1.0")
        .join("powershell.exe")
}

#[cfg(any(target_os = "windows", test))]
fn is_uac_cancelled(exit_code: Option<i32>, stderr: &str) -> bool {
    if exit_code == Some(EXIT_UAC_CANCELLED) {
        return true;
    }
    let lower = stderr.to_lowercase();
    lower.contains("canceled") || lower.contains("cancelled") || lower.contains("1223")
}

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

/// Download, extract, verify Authenticode signature, and run the official VB-CABLE installer
/// with Administrator elevation.
#[cfg(target_os = "windows")]
pub async fn install_vbcable() -> Result<(), String> {
    let work_dir = TempDirGuard::create_unique("gemacast-vbcable")
        .map_err(|e| format!("Gagal membuat folder sementara: {e}"))?;
    let zip_path = work_dir.path().join("VBCABLE_Driver_Pack.zip");
    let extract_dir = work_dir.path().join("extracted");

    std::fs::create_dir(&extract_dir)
        .map_err(|e| format!("Gagal membuat folder ekstraksi sementara: {e}"))?;

    // 1. Download official VB-CABLE ZIP over HTTPS.
    let client = reqwest::Client::builder()
        .connect_timeout(std::time::Duration::from_secs(15))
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

    let powershell = windows_powershell_path();

    // 2. Extract archive using built-in Windows PowerShell (paths passed via env vars).
    let extract_output = tokio::process::Command::new(&powershell)
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-WindowStyle",
            "Hidden",
            "-Command",
            "$ErrorActionPreference = 'Stop'; Expand-Archive -LiteralPath $env:GEMACAST_VBCABLE_ZIP -DestinationPath $env:GEMACAST_VBCABLE_DEST -Force",
        ])
        .env("GEMACAST_VBCABLE_ZIP", &zip_path)
        .env("GEMACAST_VBCABLE_DEST", &extract_dir)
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

    // 3. Verify Authenticode signature (must be Valid & signed by VB-Audio / Vincent Burel)
    //    immediately before invoking elevated UAC install (`-i -h` installs silently).
    let install_script = r#"
$ErrorActionPreference = 'Stop'
$sig = Get-AuthenticodeSignature -LiteralPath $env:GEMACAST_VBCABLE_EXE
if ($sig.Status -ne 'Valid') {
    Write-Error "AUTHENTICODE_INVALID: $($sig.Status) ($($sig.StatusMessage))"
    exit 20
}
$subject = if ($sig.SignerCertificate) { $sig.SignerCertificate.Subject } else { '' }
if ($subject -notmatch '(?i)(VB-Audio|BUREL\s+VINCENT|VINCENT\s+BUREL)') {
    Write-Error "AUTHENTICODE_UNEXPECTED_SIGNER: $subject"
    exit 21
}
try {
    $p = Start-Process -FilePath $env:GEMACAST_VBCABLE_EXE -WorkingDirectory $env:GEMACAST_VBCABLE_WD -ArgumentList '-i','-h' -Verb RunAs -Wait -PassThru -ErrorAction Stop
    if ($null -eq $p) {
        Write-Error 'START_PROCESS_NULL'
        exit 1223
    }
    exit $p.ExitCode
} catch {
    Write-Error $_.Exception.Message
    if ($_.Exception.NativeErrorCode -eq 1223 -or $_.Exception.Message -match '(?i)(canceled|cancelled|1223)') {
        exit 1223
    }
    exit 1
}
"#;

    let install_output = tokio::process::Command::new(&powershell)
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-WindowStyle",
            "Hidden",
            "-Command",
            install_script,
        ])
        .env("GEMACAST_VBCABLE_EXE", &setup_exe)
        .env("GEMACAST_VBCABLE_WD", &setup_dir)
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .await
        .map_err(|e| format!("Gagal meluncurkan installer VB-CABLE: {e}"))?;

    if !install_output.status.success() {
        let code = install_output.status.code();
        let stderr = String::from_utf8_lossy(&install_output.stderr);
        if code == Some(EXIT_AUTHENTICODE_INVALID) {
            return Err(format!(
                "Verifikasi tanda tangan digital VB-CABLE gagal: {}",
                stderr.trim()
            ));
        }
        if code == Some(EXIT_AUTHENTICODE_UNEXPECTED_SIGNER) {
            return Err(format!(
                "Installer VB-CABLE ditolak karena penandatangan tidak sesuai VB-Audio: {}",
                stderr.trim()
            ));
        }
        if is_uac_cancelled(code, &stderr) {
            return Err(
                "Pemasangan VB-CABLE dibatalkan pada dialog izin Administrator (UAC).".into(),
            );
        }
        return Err(format!(
            "Installer VB-CABLE gagal (kode {:?}): {}",
            code,
            stderr.trim()
        ));
    }

    Ok(())
}

#[cfg(not(target_os = "windows"))]
pub async fn install_vbcable() -> Result<(), String> {
    Err("Pemasangan otomatis VB-CABLE hanya tersedia di Windows.".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn temp_dir_guard_creates_unique_dirs_and_cleans_up_on_drop() {
        let p1;
        let p2;
        {
            let g1 = TempDirGuard::create_unique("gemacast-vbcable-ut").unwrap();
            let g2 = TempDirGuard::create_unique("gemacast-vbcable-ut").unwrap();
            p1 = g1.path().to_path_buf();
            p2 = g2.path().to_path_buf();
            assert_ne!(p1, p2);
            assert!(p1.is_dir());
            assert!(p2.is_dir());
            std::fs::write(p1.join("dummy.txt"), b"ok").unwrap();
        }
        assert!(!p1.exists());
        assert!(!p2.exists());
    }

    #[test]
    fn uac_cancellation_detected_by_exit_code_or_stderr() {
        assert!(is_uac_cancelled(Some(1223), ""));
        assert!(is_uac_cancelled(
            Some(1),
            "The operation was canceled by the user"
        ));
        assert!(!is_uac_cancelled(Some(1), "Generic installer error"));
        assert!(!is_uac_cancelled(Some(0), ""));
    }

    #[test]
    fn windows_powershell_path_points_under_system32() {
        let ps = windows_powershell_path();
        let lower = ps.to_string_lossy().to_lowercase();
        assert!(lower.ends_with("powershell.exe"));
        assert!(lower.contains("system32"));
    }

    #[test]
    fn find_setup_executable_locates_x64_binary() {
        let guard = TempDirGuard::create_unique("gemacast-vbcable-find").unwrap();
        let exe = guard.path().join("VBCABLE_Setup_x64.exe");
        std::fs::write(&exe, b"stub").unwrap();

        let found = find_setup_executable(guard.path());
        assert_eq!(found.as_deref(), Some(exe.as_path()));
    }
}
