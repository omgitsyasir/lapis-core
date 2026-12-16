//! Finding what an uninstall would delete. The dry run and the real run both use [`build`].

use std::path::{Path, PathBuf};

use lapis_domain::{
    GameEntity, InstallOrigin, KeptReason, Runtime, SavePathKind, SavePathRule, UninstallCategory,
    UninstallOptions, UninstallPlan, cache_paths_key,
};
use lapis_saves::{
    ResolveContext, SaveLocation, SavesError, SkipReason, list_files, resolve_rules,
};

use crate::identity::store_users;
use crate::select::{Choice, choose_for_saves};
use crate::uninstall::{Doomed, safety_locations};
use crate::uninstall_guard::{Disk, Spot, UNSAFE_PATH, refuse};
use crate::uninstall_items::{Planner, delete_order, listed_once};
use crate::uninstall_run::apply_changes;
use crate::{LaunchError, LaunchRequest, Result};

pub(crate) struct Built {
    pub plan: UninstallPlan,
    /// The plan's items, in the order they are deleted.
    pub items: Vec<Doomed>,
    /// What the safety snapshot covers: the saves, the snapshotted config and the emulator
    /// saves, as a launch snapshot does.
    pub locations: Vec<SaveLocation>,
}

#[derive(Default)]
pub(crate) struct Resolved {
    pub locations: Vec<SaveLocation>,
    /// The portable paths of the file rules that name no folder here.
    pub unresolved: Vec<String>,
}

pub(crate) fn build(
    disk: &Disk<'_>,
    game: &GameEntity,
    options: &UninstallOptions,
) -> Result<Built> {
    let id = game.id;
    let install = installed_in(game);
    let adopted = game.install_origin == InstallOrigin::Adopted && !options.allow_adopted;
    let adopted_refusal = || {
        refuse(
            "uninstall.adoptedInstall",
            "the game's files were added by hand and need allowAdopted to be deleted",
        )
    };
    if options.files && adopted {
        return Err(adopted_refusal());
    }
    let snapshots = disk.data_dir.join("save-snapshots").join(id.to_string());
    if options.snapshots && snapshots.join("restore.json").try_exists()? {
        let message = "a restore of the saves is unfinished";
        return Err(refuse("saves.restorePending", message));
    }
    let cache_rules: Vec<SavePathRule> = match options.caches {
        true => disk
            .store
            .setting(&cache_paths_key(id))?
            .unwrap_or_default(),
        false => Vec::new(),
    };
    let extra_dirs = options.caches && !options.extra_cache_dirs.is_empty();
    let files = options.files && install.is_some();
    let asked = options.saves || files || !cache_rules.is_empty() || extra_dirs;
    let wants_saves = asked && !game.save_paths.is_empty();
    let context = match wants_saves || !cache_rules.is_empty() {
        true => Some(context(disk, game, options)?),
        false => None,
    };
    let saves = match &context {
        Some(context) if wants_saves => resolve(context, &game.save_paths)?,
        _ => Resolved::default(),
    };
    if options.files
        && !options.saves
        && install.is_some()
        && let Some(rule) = saves.unresolved.iter().find(|r| is_install_relative(r))
    {
        let message = format!("the saves at '{rule}' can't be found, so they can't be kept safe");
        return Err(refuse("uninstall.savesUnresolved", message));
    }

    let prefix = match &context {
        Some(context) => context.prefix.clone(),
        None => options.prefix.clone(),
    };
    let mut planner = Planner {
        disk,
        game,
        prefix,
        items: Vec::new(),
        kept: Vec::new(),
    };
    let mut save_files = Vec::new();
    let mut links = Vec::new();
    for location in &saves.locations {
        let (files, linked) = list_files(location)?;
        save_files.extend(files);
        links.extend(linked);
    }
    if options.files {
        planner.add_install()?;
    }
    if options.saves {
        for rule in &saves.unresolved {
            planner.keep(UninstallCategory::Saves, rule, KeptReason::UnresolvedRule);
        }
        for link in links {
            planner.keep(UninstallCategory::Saves, link, KeptReason::Link);
        }
        planner.add_saves(&saves.locations)?;
    }
    if options.caches {
        if let Some(context) = context.as_ref().filter(|_| !cache_rules.is_empty()) {
            planner.add_caches(resolve(context, &cache_rules)?)?;
        }
        for dir in &options.extra_cache_dirs {
            planner.add_extra_dir(dir)?;
        }
    }
    let data = [
        (options.config_profiles, UninstallCategory::ConfigProfiles),
        (options.media, UninstallCategory::Media),
        (options.snapshots, UninstallCategory::Snapshots),
    ];
    for (_, category) in data.into_iter().filter(|(wanted, _)| *wanted) {
        planner.add_data_folder(category)?;
    }

    let fallback = || self::context(disk, game, options).ok();
    let safety = safety_locations(disk, context.clone().or_else(fallback), game, options)?;
    let Planner { items, kept, .. } = planner;
    let spots: Vec<Spot> = items.iter().map(|d| Spot::of(&d.item.path)).collect();
    if adopted && let Some(dir) = &install {
        let inside = Spot::of(dir);
        if spots.iter().any(|spot| inside.holds(spot)) {
            return Err(adopted_refusal());
        }
    }
    let safety_snapshot = check_saves(options, &items, &spots, &save_files)? || safety.held;

    let (mut items, kept) = listed_once(items, kept, &spots);
    items.sort_by_key(|d| delete_order(d.item.category));
    let state_after = (!options.remove_record).then(|| {
        let mut after = game.clone();
        apply_changes(&mut after, options);
        after.state
    });
    let plan = UninstallPlan {
        game_id: id,
        items: items.iter().map(|d| d.item.clone()).collect(),
        kept,
        safety_snapshot,
        remove_record: options.remove_record,
        state_after,
    };
    Ok(Built {
        plan,
        items,
        locations: safety.locations,
    })
}

/// The data folder's folder of a category that has one.
pub(crate) fn data_folder(
    data_dir: &Path,
    game: &GameEntity,
    category: UninstallCategory,
) -> Option<PathBuf> {
    let name = match category {
        UninstallCategory::ConfigProfiles => "config-profiles",
        UninstallCategory::Media => "media",
        UninstallCategory::Snapshots => "save-snapshots",
        _ => return None,
    };
    Some(data_dir.join(name).join(game.id.to_string()))
}

pub(crate) fn installed_in(game: &GameEntity) -> Option<PathBuf> {
    game.install_dir
        .clone()
        .filter(|_| game.is_installed_here())
}

/// What the game's paths resolve against, as a save operation would with no request.
fn context(
    disk: &Disk<'_>,
    game: &GameEntity,
    options: &UninstallOptions,
) -> Result<ResolveContext> {
    let request = LaunchRequest::default();
    let runtime = match choose_for_saves(game, &request, disk.host.os, disk.host.arch) {
        Ok(Choice::Action(action)) => action.runtime,
        Ok(Choice::Rom(_)) | Err(_) => Runtime::Native,
    };
    let prefix = match runtime {
        Runtime::Native => None,
        Runtime::Wine | Runtime::Proton => {
            Some(options.prefix.clone().ok_or(LaunchError::RunnerRequired)?)
        }
    };
    Ok(ResolveContext {
        env: disk.host.clone(),
        runtime,
        install_dir: installed_in(game).unwrap_or_default(),
        prefix,
        users: store_users(disk.store, game)?,
    })
}

/// Only locations with a full path are kept, so nothing resolves against the working folder.
fn resolve(context: &ResolveContext, rules: &[SavePathRule]) -> Result<Resolved> {
    let resolution = match resolve_rules(context, rules) {
        Ok(resolution) => resolution,
        Err(SavesError::PrefixNotFound(_)) => {
            let here = |r: &&SavePathRule| {
                r.kind == SavePathKind::File && r.applies_to(context.env.os, context.runtime)
            };
            return Ok(Resolved {
                locations: Vec::new(),
                unresolved: rules.iter().filter(here).map(|r| r.path.clone()).collect(),
            });
        }
        Err(error) => return Err(error.into()),
    };
    let (locations, relative): (Vec<_>, Vec<_>) = resolution
        .locations
        .into_iter()
        .partition(|l| l.path.is_absolute());
    let unresolved = resolution
        .skipped
        .into_iter()
        .filter(|s| s.reason != SkipReason::Registry)
        .map(|s| s.path)
        .chain(relative.into_iter().map(|l| l.rule))
        .collect();
    Ok(Resolved {
        locations,
        unresolved,
    })
}

/// Whether the folder a portable path names could be inside the install folder.
fn is_install_relative(path: &str) -> bool {
    let path = path.replace('\\', "/");
    if path.contains("{InstallDir}") {
        return true;
    }
    let first = path.split('/').next().unwrap_or_default();
    let drive = first.len() == 2 && first.ends_with(':');
    let variable = first == "~"
        || first.starts_with('$')
        || (first.starts_with('%') && first.matches('%').count() > 1)
        // An account token says nothing about where the folder is.
        || (first.starts_with('{') && first.ends_with('}') && !first.starts_with("{Store"));
    !(path.starts_with('/') || drive || variable)
}

/// Refuses to lose saves that were to stay, and says whether to record them first.
fn check_saves(
    options: &UninstallOptions,
    items: &[Doomed],
    spots: &[Spot],
    save_files: &[PathBuf],
) -> Result<bool> {
    let saves: Vec<Spot> = save_files.iter().map(|f| Spot::of(f)).collect();
    let mut at_risk = false;
    for (doomed, spot) in items.iter().zip(spots) {
        let item = &doomed.item;
        let holds = saves.iter().any(|save| match item.folder {
            true => spot.holds(save),
            false => spot == save,
        });
        if !holds || options.saves {
            continue;
        }
        if item.category == UninstallCategory::Caches {
            let message = format!("'{}' holds saves that are to stay", item.path.display());
            return Err(refuse(UNSAFE_PATH, message));
        }
        if item.folder {
            if options.snapshots {
                let message = "the saves are in a folder that goes, and so would their history";
                return Err(refuse("uninstall.savesWouldBeLost", message));
            }
            at_risk = true;
        }
    }
    Ok(!options.snapshots && (at_risk || (options.saves && !save_files.is_empty())))
}
