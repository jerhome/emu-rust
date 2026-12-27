//! Which core plays an arcade game (design v8.5 section 7). Pure: the only answer to that question, for the card, the
//! title, the sort, « Infos », the cover and the launch.

use emu_assets::cores::CoreId;
use emu_library::{ArcadeCheck, ArcadeGame, ArcadeStatus, Game};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PickReason {
    /// The user keeps this core for this game.
    Kept,
    /// Its list says that the game is complete.
    Complete,
    Default,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ArcadePick {
    pub core: CoreId,
    pub installed: bool,
    pub in_machine: bool,
    pub why: PickReason,
}

/// Why the core offered for a game does not start it at once.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct CoreOffer {
    /// Its list says that the game is whole.
    pub complete: bool,
    pub installed: bool,
    /// It is not in the arcade machine: accepted, it joins it.
    pub joins: bool,
}

/// `machine`: cores of the definition, only them. A list core out of the machine is known by `game.checks` alone.
/// `preferred`: « Core utilisé » of the cores screen. `None`: `machine` is empty.
pub(crate) fn pick_core(
    game: &ArcadeGame,
    machine: &[CoreId],
    installed: &[CoreId],
    preferred: Option<&CoreId>,
) -> Option<ArcadePick> {
    let preferred = preferred.filter(|core| machine.contains(core));
    let pick = |core: &CoreId, why| ArcadePick {
        core: core.clone(),
        installed: installed.contains(core),
        in_machine: machine.contains(core),
        why,
    };
    let kept = game.kept_core.as_deref().and_then(CoreId::new);
    if let Some(core) = kept.filter(|core| machine.contains(core)) {
        return Some(pick(&core, PickReason::Kept));
    }
    let complete = game
        .checks
        .iter()
        .filter(|c| c.status == ArcadeStatus::Complete)
        .filter_map(|c| CoreId::new(&c.core))
        .map(|core| pick(&core, PickReason::Complete))
        // The first of equals, so fbneo: the checks follow `ARCADE_SOURCES`.
        .min_by_key(|p| (!p.in_machine, !p.installed, Some(&p.core) != preferred));
    let default = default_core(machine, installed, preferred)?;
    Some(complete.unwrap_or_else(|| pick(default, PickReason::Default)))
}

/// The core of the machine that plays a game no list calls complete. Nothing installed: the one to install.
fn default_core<'a>(
    machine: &'a [CoreId],
    installed: &[CoreId],
    preferred: Option<&'a CoreId>,
) -> Option<&'a CoreId> {
    let usable = |core: &&CoreId| installed.contains(core);
    let fbneo = machine.iter().find(|core| core.as_str() == "fbneo");
    preferred
        .filter(usable)
        .or(fbneo.filter(usable))
        .or_else(|| machine.iter().find(usable))
        .or(preferred)
        .or(machine.first())
}

/// An installed core of the machine that is not `core`: the second choice of an offer.
pub(crate) fn other_core(
    machine: &[CoreId],
    installed: &[CoreId],
    preferred: Option<&CoreId>,
    core: &CoreId,
) -> Option<CoreId> {
    let others: Vec<CoreId> = installed.iter().filter(|c| *c != core).cloned().collect();
    default_core(machine, &others, preferred)
        .filter(|c| others.contains(c))
        .cloned()
}

/// The title in the list of `core`, else in the first list that knows the game.
pub(crate) fn shown_title<'a>(game: &'a Game, arcade: &'a ArcadeGame, core: &CoreId) -> &'a str {
    let title = |c: &'a ArcadeCheck| c.title.as_deref();
    check_of(arcade, core)
        .and_then(title)
        .or_else(|| arcade.checks.iter().find_map(title))
        .unwrap_or(&game.title)
}

pub(crate) fn check_of<'a>(arcade: &'a ArcadeGame, core: &CoreId) -> Option<&'a ArcadeCheck> {
    arcade.checks.iter().find(|c| c.core == core.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(core: &str) -> CoreId {
        CoreId::new(core).unwrap()
    }

    fn ids(cores: &[&str]) -> Vec<CoreId> {
        cores.iter().map(|c| id(c)).collect()
    }

    fn game(checks: &[(&str, ArcadeStatus)]) -> ArcadeGame {
        let check = |(core, status): &(&str, ArcadeStatus)| ArcadeCheck {
            core: (*core).to_owned(),
            title: None,
            status: *status,
            missing: Vec::new(),
            poor: false,
            samples: None,
        };
        ArcadeGame {
            kept_core: None,
            checks: checks.iter().map(check).collect(),
        }
    }

    /// `core`, then `+` when installed and `!` when out of the machine.
    fn picked(
        game: &ArcadeGame,
        machine: &[&str],
        installed: &[&str],
        preferred: Option<&str>,
    ) -> (String, PickReason) {
        let preferred = preferred.map(id);
        let pick = pick_core(game, &ids(machine), &ids(installed), preferred.as_ref()).unwrap();
        let mut text = pick.core.to_string();
        if pick.installed {
            text.push('+');
        }
        if !pick.in_machine {
            text.push('!');
        }
        (text, pick.why)
    }

    const FB: &str = "fbneo";
    const MAME: &str = "mame2003_plus";
    const OTHER: &str = "acme_arcade";
    use ArcadeStatus::{BiosMissing, Complete, HardDisk, Unchecked, Unknown};

    #[test]
    fn a_kept_core_wins_as_long_as_it_is_in_the_machine() {
        let mut g = game(&[(FB, Complete), (MAME, BiosMissing)]);
        g.kept_core = Some(MAME.into());
        let kept = |core: &str| (core.to_owned(), PickReason::Kept);
        assert_eq!(
            picked(&g, &[FB, MAME], &[FB, MAME], None),
            kept("mame2003_plus+")
        );
        assert_eq!(picked(&g, &[FB, MAME], &[FB], None), kept(MAME));
        let gone = picked(&g, &[FB], &[FB, MAME], None);
        assert_eq!(gone, ("fbneo+".to_owned(), PickReason::Complete));
        g.kept_core = Some("not a core".into());
        assert_eq!(picked(&g, &[FB], &[FB], None).1, PickReason::Complete);
    }

    #[test]
    fn a_complete_core_that_can_start_now_comes_first() {
        let both = game(&[(FB, Complete), (MAME, Complete)]);
        let complete = |core: &str| (core.to_owned(), PickReason::Complete);
        let machine = &[MAME, FB][..];
        assert_eq!(picked(&both, machine, machine, None), complete("fbneo+"));
        assert_eq!(
            picked(&both, machine, machine, Some(MAME)),
            complete("mame2003_plus+")
        );
        assert_eq!(
            picked(&both, machine, machine, Some(OTHER)),
            complete("fbneo+")
        );
        assert_eq!(
            picked(&both, machine, &[MAME], None),
            complete("mame2003_plus+")
        );
        // Installed, but out of the machine: it cannot start now.
        assert_eq!(
            picked(&both, &[MAME], &[FB, MAME], Some(FB)),
            complete("mame2003_plus+")
        );
        let mame = game(&[(FB, BiosMissing), (MAME, Complete)]);
        assert_eq!(
            picked(&mame, machine, machine, Some(FB)),
            complete("mame2003_plus+")
        );
    }

    #[test]
    fn a_complete_core_is_offered_when_none_can_start() {
        let complete = |core: &str| (core.to_owned(), PickReason::Complete);
        let mame = game(&[(FB, BiosMissing), (MAME, Complete)]);
        assert_eq!(picked(&mame, &[FB, MAME], &[FB], None), complete(MAME));
        assert_eq!(
            picked(&mame, &[FB], &[FB, MAME], None),
            complete("mame2003_plus+!")
        );
        assert_eq!(
            picked(&mame, &[FB], &[FB], None),
            complete("mame2003_plus!")
        );
        // The machine is what the user chose: no need to change it.
        let both = game(&[(FB, Complete), (MAME, Complete)]);
        assert_eq!(picked(&both, &[MAME], &[FB], None), complete(MAME));
        assert_eq!(picked(&both, &[OTHER], &[OTHER], None), complete("fbneo!"));
        assert_eq!(
            picked(&both, &[OTHER], &[OTHER], Some(MAME)),
            complete("fbneo!")
        );
    }

    #[test]
    fn without_a_complete_core_only_the_machine_counts() {
        let default = |core: &str| (core.to_owned(), PickReason::Default);
        for g in [
            game(&[]),
            game(&[(FB, Unchecked), (MAME, Unknown)]),
            game(&[(FB, BiosMissing), (MAME, HardDisk)]),
        ] {
            let all = &[OTHER, MAME, FB][..];
            assert_eq!(picked(&g, all, all, None), default("fbneo+"));
            assert_eq!(picked(&g, all, all, Some(MAME)), default("mame2003_plus+"));
            assert_eq!(
                picked(&g, all, &[MAME, OTHER], None),
                default("acme_arcade+")
            );
            assert_eq!(
                picked(&g, all, &[MAME], Some(FB)),
                default("mame2003_plus+")
            );
            assert_eq!(
                picked(&g, &[OTHER], &[FB, OTHER], None),
                default("acme_arcade+")
            );
            assert_eq!(
                picked(&g, &[OTHER], &[OTHER], Some(MAME)),
                default("acme_arcade+")
            );
            assert_eq!(picked(&g, all, &[], None), default(OTHER));
            assert_eq!(picked(&g, all, &[], Some(MAME)), default(MAME));
        }
        assert_eq!(
            pick_core(&game(&[(FB, Complete)]), &[], &ids(&[FB]), None),
            None
        );
    }

    #[test]
    fn the_title_is_that_of_the_core_used() {
        let entry = crate::library::tests::game(1, "arcade", "outrun", None);
        let mut g = game(&[(FB, Complete), (MAME, Complete), ("third", Unknown)]);
        assert_eq!(shown_title(&entry, &g, &id(FB)), "outrun");
        g.checks[1].title = Some("Out Run (MAME)".into());
        assert_eq!(shown_title(&entry, &g, &id(FB)), "Out Run (MAME)");
        g.checks[0].title = Some("Out Run (FBNeo)".into());
        assert_eq!(shown_title(&entry, &g, &id(FB)), "Out Run (FBNeo)");
        assert_eq!(shown_title(&entry, &g, &id(MAME)), "Out Run (MAME)");
        assert_eq!(shown_title(&entry, &g, &id(OTHER)), "Out Run (FBNeo)");
        assert_eq!(shown_title(&entry, &g, &id("third")), "Out Run (FBNeo)");
    }
}
