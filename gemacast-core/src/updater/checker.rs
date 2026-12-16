use reqwest::Client;

use super::AvailableUpdate;
use super::manifest::ReleaseManifest;
use super::retry::RetryPolicy;
use crate::domain::error::UpdaterError;

pub const UPDATER_URL: &str =
    "https://github.com/UsikaDesu/gemacast-revived/releases/latest/download/updater.json";

pub struct UpdateChecker {
    manifest_url: String,
    http_client: Client,
    retry_policy: RetryPolicy,
}

impl UpdateChecker {
    pub fn latest_release() -> Self {
        let http_client = Client::builder()
            .connect_timeout(std::time::Duration::from_secs(10))
            .timeout(std::time::Duration::from_secs(20))
            .build()
            .unwrap_or_else(|_| Client::new());
        Self {
            manifest_url: UPDATER_URL.to_string(),
            http_client,
            retry_policy: RetryPolicy::for_network_requests(),
        }
    }

    pub async fn find_available_update(
        &self,
        current_version: &str,
        platform_key: &str,
    ) -> Result<Option<AvailableUpdate>, UpdaterError> {
        let installed_version = semver::Version::parse(current_version).map_err(|source| {
            UpdaterError::InvalidCurrentVersion {
                version: current_version.to_string(),
                source,
            }
        })?;

        tracing::info!("Checking for updates (current: v{installed_version})...");

        let Some(manifest) = self.fetch_latest_manifest().await? else {
            tracing::info!(
                "No published release manifest found yet (HTTP 404); treating as up to date"
            );
            return Ok(None);
        };
        let update = manifest.newer_release_for(&installed_version, platform_key)?;

        if let Some(update) = &update {
            tracing::info!("Update available: v{}", update.version);
        } else {
            tracing::info!("App is up to date (v{installed_version})");
        }

        Ok(update)
    }

    async fn fetch_latest_manifest(&self) -> Result<Option<ReleaseManifest>, UpdaterError> {
        let Some(manifest_json) = self.retry_policy.run(|| self.fetch_manifest_json()).await?
        else {
            return Ok(None);
        };

        ReleaseManifest::from_json(&manifest_json).map(Some)
    }

    async fn fetch_manifest_json(&self) -> Result<Option<String>, UpdaterError> {
        let response = self
            .http_client
            .get(&self.manifest_url)
            .send()
            .await
            .map_err(UpdaterError::ManifestRequestFailed)?;

        if response.status() == reqwest::StatusCode::NOT_FOUND {
            return Ok(None);
        }

        let response = response
            .error_for_status()
            .map_err(|error| match error.status() {
                Some(status) => UpdaterError::ManifestHttpStatus {
                    status,
                    source: error,
                },
                None => UpdaterError::ManifestRequestFailed(error),
            })?;

        response
            .text()
            .await
            .map(Some)
            .map_err(UpdaterError::ManifestBodyReadFailed)
    }
}
