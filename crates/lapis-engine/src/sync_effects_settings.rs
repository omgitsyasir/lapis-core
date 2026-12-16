//! After a merge: tell what settings and configs changed, and start the processes of the
//! extensions whose config changed over (`protocol/v1/lapis-sync.md` §5.3).

use std::sync::Arc;

use lapis_store::MergeReport;

use crate::engine::Inner;
use crate::sync_effects::blocking;
use crate::{EngineEvent, remote_open, services};

pub(crate) async fn announce_settings(inner: &Arc<Inner>, report: &MergeReport) {
    if report.game_settings_changed.is_empty()
        && report.host_settings_changed.is_empty()
        && report.extension_configs_changed.is_empty()
    {
        return;
    }
    let (games, configs) = (
        report.game_settings_changed.clone(),
        report.extension_configs_changed.clone(),
    );
    // The recorded id of what is installed; the entity's own otherwise.
    let resolved = blocking(inner, move |inner| {
        let recorded = |entity: &str| inner.manager.recorded_id(entity).ok();
        let games: Vec<_> = games
            .into_iter()
            .map(|(game, entity)| {
                let id = recorded(&entity).unwrap_or(entity);
                (game, id)
            })
            .collect();
        let configs: Vec<_> = configs
            .into_iter()
            .map(|entity| (recorded(&entity), entity))
            .collect();
        Ok((games, configs))
    })
    .await;
    let Ok((games, configs)) = resolved else {
        return;
    };
    for (game_id, extension_id) in games {
        inner.publish(EngineEvent::GameExtensionSettingsChanged {
            game_id,
            extension_id,
        });
    }
    for host in &report.host_settings_changed {
        inner.publish(EngineEvent::HostSettingsChanged { host: host.clone() });
    }
    for (recorded, entity) in configs {
        let id = recorded.clone().unwrap_or(entity);
        inner.publish(EngineEvent::ExtensionConfigChanged { id: id.clone() });
        if recorded.is_some() {
            remote_open::restart_if_running(inner, &id).await;
            services::restart_if_running(inner, &id);
        }
    }
}
