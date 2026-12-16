//! Choosing what a launch runs, and what a save operation goes by.

use lapis_domain::{ActionKind, Arch, CanonicalId, GameEntity, LaunchAction, Os, RomEntry};

use crate::{LaunchError, LaunchRequest, Result};

#[derive(Debug)]
pub(crate) enum Choice<'a> {
    Action(&'a LaunchAction),
    Rom(&'a RomEntry),
}

/// The requested ROM or action (by id, else by name), else the best game action for this
/// host, else the first disc.
pub(crate) fn choose<'a>(
    game: &'a GameEntity,
    request: &LaunchRequest,
    host: Os,
    arch: Arch,
) -> Result<Choice<'a>> {
    if let Some(wanted) = &request.rom {
        let rom = game.roms.iter().find(|r| r.path == *wanted);
        return rom
            .map(Choice::Rom)
            .ok_or_else(|| LaunchError::UnknownRom(wanted.clone()));
    }
    let branch = game.version.as_ref().and_then(|v| v.branch.as_deref());
    let runs_here = |a: &&LaunchAction| runs_on(a, host);
    let on_branch = |a: &LaunchAction| a.branch.is_none() || a.branch.as_deref() == branch;

    if let Some(wanted) = &request.action {
        let here = || game.actions.iter().filter(runs_here);
        let mut matches: Vec<_> = here().filter(|a| a.id == *wanted).collect();
        if matches.is_empty() {
            matches = here().filter(|a| a.name == *wanted).collect();
        }
        // An unfit branch or architecture is still allowed, but comes last.
        matches.sort_by_key(|a| {
            let arch_rank = arch_rank(arch, a.arch).unwrap_or(u8::MAX);
            (!on_branch(a), arch_rank, !a.is_primary)
        });
        let usable = || matches.iter().filter(|a| missing_dlc(game, a).is_none());
        if let Some(action) = usable().find(|a| !a.pending) {
            return Ok(Choice::Action(action));
        }
        // Received from another device and not yet accepted here.
        if let Some(action) = usable().next() {
            return Err(LaunchError::ActionPending(action.id.clone()));
        }
        let locked = matches
            .first()
            .and_then(|a| Some((a.name.clone(), missing_dlc(game, a)?)));
        return Err(match locked {
            Some((action, dlc)) => LaunchError::DlcRequired { action, dlc },
            None => LaunchError::UnknownAction(wanted.clone()),
        });
    }

    let candidates = || {
        game.actions.iter().filter(runs_here).filter(|a| {
            a.kind == ActionKind::Game && on_branch(a) && missing_dlc(game, a).is_none()
        })
    };
    let automatic = candidates()
        .filter(|a| !a.pending)
        .filter_map(|a| Some((a, arch_rank(arch, a.arch)?)))
        // The first of equals wins, so list position breaks ties.
        .min_by_key(|(a, arch_rank)| (!a.is_primary, a.branch.is_none(), *arch_rank));
    if let Some((action, _)) = automatic {
        return Ok(Choice::Action(action));
    }
    let rom = game.roms.iter().min_by_key(|r| (r.disc_number, &r.path));
    match rom {
        Some(rom) => Ok(Choice::Rom(rom)),
        // Only actions waiting for the player's acceptance would have matched.
        None => Err(candidates()
            .find(|a| a.pending && arch_rank(arch, a.arch).is_some())
            .map_or(LaunchError::NothingToRun, |a| {
                LaunchError::ActionPending(a.id.clone())
            })),
    }
}

/// What decides where the saves are. Unlike a launch this is not gated, so that saves can be
/// backed up when nothing may run: an action for another branch or processor, of another
/// kind or needing DLC that isn't owned still says which runtime the game uses.
pub(crate) fn choose_for_saves<'a>(
    game: &'a GameEntity,
    request: &LaunchRequest,
    host: Os,
    arch: Arch,
) -> Result<Choice<'a>> {
    match choose(game, request, host, arch) {
        Err(
            error @ (LaunchError::NothingToRun
            | LaunchError::DlcRequired { .. }
            | LaunchError::ActionPending(_)),
        ) => any_action(game, request.action.as_deref(), host)
            .map(Choice::Action)
            .ok_or(error),
        other => other,
    }
}

/// The action for this OS that comes closest to one a launch would take.
fn any_action<'a>(
    game: &'a GameEntity,
    wanted: Option<&str>,
    host: Os,
) -> Option<&'a LaunchAction> {
    let branch = game.version.as_ref().and_then(|v| v.branch.as_deref());
    let here = || game.actions.iter().filter(|a| runs_on(a, host));
    let mut matches: Vec<_> = match wanted {
        Some(wanted) => here().filter(|a| a.id == wanted).collect(),
        None => here().collect(),
    };
    if let Some(wanted) = wanted
        && matches.is_empty()
    {
        matches = here().filter(|a| a.name == wanted).collect();
    }
    // The first of equals wins, so list position breaks ties.
    matches.into_iter().min_by_key(|a| {
        let off_branch = a.branch.is_some() && a.branch.as_deref() != branch;
        (a.kind != ActionKind::Game, off_branch, !a.is_primary)
    })
}

fn runs_on(action: &LaunchAction, host: Os) -> bool {
    action.os.is_empty() || action.os.contains(&action.runtime.guest_os(host))
}

/// How well a binary for `wanted` suits `host`, lower being better; `None` if it can't run.
fn arch_rank(host: Arch, wanted: Option<Arch>) -> Option<u8> {
    let order: &[Option<Arch>] = match host {
        Arch::X64 => &[Some(Arch::X64), None, Some(Arch::X86)],
        Arch::X86 => &[Some(Arch::X86), None],
        Arch::Arm64 => &[Some(Arch::Arm64), None, Some(Arch::X64), Some(Arch::X86)],
    };
    (0..)
        .zip(order)
        .find(|(_, a)| **a == wanted)
        .map(|(i, _)| i)
}

/// The DLC `action` needs and the player doesn't own.
fn missing_dlc(game: &GameEntity, action: &LaunchAction) -> Option<CanonicalId> {
    let wanted = action.requires_dlc.as_ref()?;
    let owned = game
        .dlc
        .iter()
        .any(|d| d.owned && d.canonical_id.as_ref() == Some(wanted));
    (!owned).then(|| wanted.clone())
}

#[cfg(test)]
#[path = "select_tests.rs"]
mod tests;
