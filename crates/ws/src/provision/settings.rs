//! Claude Code's settings, `~/.claude/settings.json`: the person's file, with the repository's
//! two layers put into it (the phase 3 design, section 6).

use std::path::Path;

use super::rules::{self, LISTS, Lists};
use crate::core::json::{self, Json};

/// The repository's two layers, of a shape that `merge` can take.
pub struct Layers {
    pub seed: Json,
    pub enforced: Json,
    /// The permission lists of the enforced one.
    pub lists: Lists,
}

/// The layers in this checkout. An error names the file and the place: a layer of another shape
/// could take something of the person's away, or never come to rest (the design's 4.4), so none
/// of those reaches the merge.
pub fn layers(repo: &Path) -> Result<Layers, String> {
    let read = |file: &str| {
        let path = repo.join("dotfiles/claude").join(file);
        let said = |why: &dyn std::fmt::Display| format!("{}: {why}", path.display());
        let text = std::fs::read_to_string(&path).map_err(|error| said(&error))?;
        json::read_private(&text).map_err(|fault| said(&fault))
    };
    Layers::new(read(SEED)?, read(ENFORCED)?)
}

const SEED: &str = "settings.seed.json";
const ENFORCED: &str = "settings.enforced.json";

impl Layers {
    pub fn new(seed: Json, enforced: Json) -> Result<Layers, String> {
        for (layer, file) in [(&seed, SEED), (&enforced, ENFORCED)] {
            if !is_object(layer) {
                return Err(format!("{file} is not an object"));
            }
            for name in ["permissions", "hooks"] {
                if layer.get(name).is_some_and(|value| !is_object(value)) {
                    return Err(format!("{file}: `{name}` is not an object"));
                }
            }
        }
        for (name, value) in members(&enforced) {
            if has_null(value) {
                return Err(format!("{ENFORCED}: there is a null in `{name}`"));
            }
            if is_object(value) && seed.get(name).is_some_and(is_object) {
                let both = format!("`{name}` is an object there and in {ENFORCED}");
                return Err(format!("{SEED}: {both}, and only one of them can have it"));
            }
        }
        for (event, groups) in enforced.get("hooks").map_or(&[][..], members) {
            let is_sound = |group: &Json| match group.get("hooks") {
                Some(Json::Array(hooks)) => !hooks.is_empty() && hooks.iter().all(is_ours),
                _ => false,
            };
            if !matches!(groups, Json::Array(groups) if groups.iter().all(is_sound)) {
                return Err(format!(
                    "{ENFORCED}: `hooks.{event}` is not a list of groups that each have hooks, \
                     all of them running a file in ~/.claude/hooks/ or ~/.claude/notify.sh"
                ));
            }
        }
        let listed = rules::lists(seed.get("permissions"));
        if listed.iter().any(Option::is_some) {
            // (`merge` takes none from there, and would say nothing of it.)
            return Err(format!("{SEED}: a permission list belongs in {ENFORCED}"));
        }
        let mut lists = Lists::default();
        let named = rules::lists(enforced.get("permissions"));
        for ((list, named), name) in lists.iter_mut().zip(named).zip(LISTS) {
            if named.is_some() {
                let why = || format!("{ENFORCED}: `permissions.{name}` is not a list of texts");
                *list = Some(rules::texts(named).ok_or_else(why)?);
            }
        }
        Ok(Layers {
            seed,
            enforced,
            lists,
        })
    }
}

fn is_object(value: &Json) -> bool {
    matches!(value, Json::Object(_))
}

pub(super) fn members(value: &Json) -> &[(String, Json)] {
    match value {
        Json::Object(members) => members,
        _ => &[],
    }
}

fn has_null(value: &Json) -> bool {
    match value {
        Json::Null => true,
        Json::Array(items) => items.iter().any(has_null),
        value => members(value).iter().any(|(_, value)| has_null(value)),
    }
}

/// `seed`, then `live`, then `enforced`, later ones winning (6.1): objects are merged member by
/// member, an array is one value. The order is the live file's; what it did not have comes at
/// the end. In a hook event the enforced layer names, its groups come first and then the live
/// ones that are someone else's (`theirs`).
///
/// `permissions.allow`, `ask` and `deny`, and a `permissions` that is no object, are left as
/// the live file has them: `rules` settles those.
pub fn merge(seed: &Json, live: &Json, enforced: &Json) -> Json {
    let mut result = live.clone();
    for (layer, wins) in [(seed, false), (enforced, true)] {
        lay(&mut result, &without_the_lists(layer, live), wins);
    }
    let (Some(Json::Object(ours)), Some(mut hooks)) =
        (enforced.get("hooks"), result.get("hooks").cloned())
    else {
        return result;
    };
    for (event, groups) in ours {
        let Json::Array(groups) = groups else {
            continue;
        };
        let live = live.get("hooks").and_then(|hooks| hooks.get(event));
        let both = groups.iter().cloned().chain(theirs(live, groups));
        hooks.set(event, Json::Array(both.collect()));
    }
    result.set("hooks", hooks);
    result
}

/// How many of the values in `was` are others in `now`, or not there: of an object each member by
/// itself, of anything else the whole.
pub fn changed(was: &Json, now: Option<&Json>) -> usize {
    match (was, now) {
        (Json::Object(members), Some(now @ Json::Object(_))) => {
            let changed = |(name, value): &(String, Json)| changed(value, now.get(name));
            members.iter().map(changed).sum()
        }
        (was, now) => usize::from(!now.is_some_and(|now| now.same(was))),
    }
}

/// `layer`'s members put into `into`: where both have one, objects are gone into, and of
/// anything else the layer's is taken if it `wins`.
fn lay(into: &mut Json, layer: &Json, wins: bool) {
    let (Json::Object(held), Json::Object(members)) = (into, layer) else {
        return;
    };
    for (name, value) in members {
        match held.iter_mut().find(|(known, _)| known == name) {
            None => held.push((name.clone(), value.clone())),
            Some((_, slot @ Json::Object(_))) if matches!(value, Json::Object(_)) => {
                lay(slot, value, wins);
            }
            Some((_, slot)) if wins => *slot = value.clone(),
            Some(_) => {}
        }
    }
}

/// `layer` without the permission lists, or without `permissions` at all where the live one is
/// no object.
fn without_the_lists(layer: &Json, live: &Json) -> Json {
    let mut layer = layer.clone();
    if let Json::Object(members) = &mut layer {
        if !matches!(live.get("permissions"), None | Some(Json::Object(_))) {
            members.retain(|(name, _)| name != "permissions");
        }
        for (name, value) in members {
            if let (true, Json::Object(held)) = (name == "permissions", value) {
                held.retain(|(name, _)| !LISTS.contains(&name.as_str()));
            }
        }
    }
    layer
}

/// The live groups of an event that are someone else's: not one that equals a group of ours,
/// and without each hook that runs a file of ours (an older enforced layer put it there). A
/// group left with no hooks goes, and so does what is no group.
fn theirs(live: Option<&Json>, ours: &[Json]) -> Vec<Json> {
    let Some(Json::Array(groups)) = live else {
        return Vec::new();
    };
    let mut kept = Vec::new();
    for group in groups {
        if !matches!(group, Json::Object(_)) || ours.iter().any(|one| one.same(group)) {
            continue;
        }
        let mut group = group.clone();
        if let Some(Json::Array(hooks)) = group.get("hooks") {
            let hooks: Vec<Json> = hooks
                .iter()
                .filter(|hook| !is_ours(hook))
                .cloned()
                .collect();
            if hooks.is_empty() {
                continue;
            }
            group.set("hooks", Json::Array(hooks));
        }
        kept.push(group);
    }
    kept
}

/// Whether a hook's command runs a file of ours: `.claude/hooks/…` or `.claude/notify.sh` after
/// a separator, either kind. A command that is no text is searched as its JSON.
fn is_ours(hook: &Json) -> bool {
    let command = match hook.get("command") {
        None => return false,
        Some(Json::String(text)) => text.clone(),
        Some(other) => json::write_compact(other).unwrap_or_default(),
    };
    let command = command.replace('\\', "/");
    ["/.claude/hooks/", "/.claude/notify.sh"]
        .iter()
        .any(|file| command.contains(file))
}
