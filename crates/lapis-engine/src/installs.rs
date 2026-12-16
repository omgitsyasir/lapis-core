//! Installing and updating extensions from releases. The network work runs on a thread of its
//! own, which shutdown leaves behind rather than waits for; a commit is always waited for.
//!
//! A token is used for the call it came with and kept nowhere.

use std::fmt;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;

use chrono::Utc;
use lapis_domain::InstalledExtension;
use lapis_extensions::{
    ExtensionError, Fetched, InstallRequest, ReleaseToken, RepoRef, UpdateCheck,
};
use serde::{Deserialize, Serialize};
use tokio::sync::oneshot;

use crate::diagnostics::extension_entries;
use crate::engine::Inner;
use crate::{EngineError, EngineEvent, LapisEngine, Result};

/// Which release to install. Without any of the first three, the newest release's
/// `lapis-extension-{platform}.zip`.
#[derive(Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct InstallOptions {
    /// Exactly this release, which may be a prerelease.
    pub tag: Option<String>,
    /// Only tags that start with this, for a repository holding several extensions.
    pub tag_prefix: Option<String>,
    /// The asset's name, with `*`, `?` and `{platform}`.
    pub asset_pattern: Option<String>,
    /// For a private repository.
    pub github_token: Option<String>,
}

impl fmt::Debug for InstallOptions {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("InstallOptions")
            .field("tag", &self.tag)
            .field("tag_prefix", &self.tag_prefix)
            .field("asset_pattern", &self.asset_pattern)
            .field("github_token", &redacted(&self.github_token))
            .finish()
    }
}

#[derive(Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct UpdateOptions {
    /// For private repositories.
    pub github_token: Option<String>,
}

impl fmt::Debug for UpdateOptions {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("UpdateOptions")
            .field("github_token", &redacted(&self.github_token))
            .finish()
    }
}

fn redacted(token: &Option<String>) -> Option<&'static str> {
    token.as_ref().map(|_| "<redacted>")
}

/// Where one extension that came from a release stands.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtensionUpdate {
    pub extension_id: String,
    pub installed_version: String,
    pub installed_tag: String,
    /// `None` when the check failed.
    pub latest_tag: Option<String>,
    pub available: bool,
    pub error: Option<EngineError>,
}

impl From<UpdateCheck> for ExtensionUpdate {
    fn from(check: UpdateCheck) -> Self {
        let (latest, error) = match check.latest {
            Ok(latest) => (Some(latest), None),
            Err(error) => (None, Some(EngineError::of_extension(&error))),
        };
        Self {
            extension_id: check.target.extension_id,
            installed_version: check.target.installed_version,
            installed_tag: check.target.origin.tag,
            available: latest.as_ref().is_some_and(|l| l.available),
            latest_tag: latest.map(|l| l.tag),
            error,
        }
    }
}

impl LapisEngine {
    /// Downloads an extension from the releases of `owner/repo` and puts it in the first
    /// extension folder. A new install is never enabled by this; an update keeps the
    /// player's choice.
    pub async fn install_extension(
        &self,
        repo: &str,
        options: InstallOptions,
    ) -> Result<InstalledExtension> {
        let repo = repo.to_owned();
        self.run(|inner| async move {
            let request = InstallRequest {
                repo: RepoRef::parse(&repo)?,
                tag: options.tag,
                tag_prefix: options.tag_prefix,
                asset_pattern: options.asset_pattern,
                token: ReleaseToken::parse(options.github_token)?,
            };
            let manager = Arc::clone(&inner.manager);
            let source = Arc::clone(&inner.releases);
            let fetched = inner
                .network(move |cancel| Ok(manager.fetch(source.as_ref(), &request, cancel)?))
                .await?;
            commit(inner, fetched).await
        })
        .await
    }

    /// Installs a `lapis-extension-<platform>.zip` that is on disk, such as one a friend
    /// sent. A new install is never enabled by this, and an id that came from a GitHub
    /// release is refused (`extension.sourceConflict`).
    pub async fn install_extension_file(&self, archive: &Path) -> Result<InstalledExtension> {
        let archive = archive.to_path_buf();
        self.run(|inner| async move {
            let manager = Arc::clone(&inner.manager);
            let fetched =
                crate::blocking_count::spawn(move || manager.fetch_file(&archive)).await??;
            commit(inner, fetched).await
        })
        .await
    }

    /// Installs an unpacked package folder (one holding a `lapis-extension.json`) by copying
    /// the manifest and exactly the files it lists. The same integrity checks as a zip apply,
    /// and links are refused. A new install is never enabled by this.
    pub async fn install_extension_folder(&self, path: &Path) -> Result<InstalledExtension> {
        let path = path.to_path_buf();
        self.run(|inner| async move {
            let manager = Arc::clone(&inner.manager);
            let fetched =
                crate::blocking_count::spawn(move || manager.fetch_folder(&path)).await??;
            commit(inner, fetched).await
        })
        .await
    }

    /// Asks after every extension that came from a release. One that can't be checked says
    /// why in its entry.
    pub async fn check_extension_updates(
        &self,
        options: UpdateOptions,
    ) -> Result<Vec<ExtensionUpdate>> {
        self.run(|inner| async move {
            let token = ReleaseToken::parse(options.github_token)?;
            let manager = Arc::clone(&inner.manager);
            let targets = crate::blocking_count::spawn(move || manager.update_targets()).await??;
            let manager = Arc::clone(&inner.manager);
            let source = Arc::clone(&inner.releases);
            let checks = inner
                .network(move |_| {
                    Ok(manager.check_updates(source.as_ref(), targets, token.as_ref()))
                })
                .await?;
            Ok(checks.into_iter().map(Into::into).collect())
        })
        .await
    }

    /// Installs the newer release of an extension, chosen as it was installed. `None` when
    /// there is none.
    pub async fn update_extension(
        &self,
        id: &str,
        options: UpdateOptions,
    ) -> Result<Option<InstalledExtension>> {
        let id = id.to_owned();
        self.run(|inner| async move {
            let token = ReleaseToken::parse(options.github_token)?;
            let manager = Arc::clone(&inner.manager);
            let target = crate::blocking_count::spawn(move || manager.update_target(&id)).await??;
            let manager = Arc::clone(&inner.manager);
            let source = Arc::clone(&inner.releases);
            let fetched = inner
                .network(move |cancel| {
                    Ok(manager.fetch_update(source.as_ref(), &target, token, cancel)?)
                })
                .await?;
            match fetched {
                Some(fetched) => commit(inner, fetched).await.map(Some),
                None => Ok(None),
            }
        })
        .await
    }
}

impl Inner {
    /// Runs `work` on a thread that nothing waits for. Once shutdown begins it is told to
    /// stop, and whatever it still produces is dropped.
    async fn network<T: Send + 'static>(
        &self,
        work: impl FnOnce(&AtomicBool) -> Result<T> + Send + 'static,
    ) -> Result<T> {
        let mut stopping = self.stopping.subscribe();
        let cancel = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&cancel);
        let (send, answer) = oneshot::channel();
        // Not a blocking task: a runtime that is dropped waits for those.
        thread::Builder::new()
            .name("lapis-releases".to_owned())
            .spawn(move || {
                let _ = send.send(work(&flag));
            })
            .map_err(ExtensionError::Io)?;
        tokio::select! {
            biased;
            _ = stopping.wait_for(|stopping| *stopping) => {
                cancel.store(true, Ordering::SeqCst);
                Err(EngineError::shutting_down())
            }
            answer = answer => answer.map_err(|_| {
                ExtensionError::DownloadFailed("it stopped unexpectedly".to_owned())
            })?,
        }
    }
}

/// Puts the package in place. A process of the extension that runs is stopped first and
/// started again after, with the new package or, when the replace failed, the old one.
async fn commit(inner: Arc<Inner>, fetched: Fetched) -> Result<InstalledExtension> {
    let id = fetched.extension_id().to_owned();
    let held = crate::daemon_swap::suspend(&inner, &id).await;
    let shared = Arc::clone(&inner);
    let committed = crate::blocking_count::spawn(move || {
        let installed = shared.manager.commit(fetched, Utc::now())?;
        if let Ok(errors) = shared.manager.errors() {
            shared.log.write(extension_entries(&errors));
        }
        shared.publish(EngineEvent::ExtensionsChanged);
        Ok(installed)
    })
    .await;
    crate::daemon_swap::resume(&inner, &id, held).await;
    committed?
}

#[cfg(test)]
#[path = "installs_tests.rs"]
mod tests;
