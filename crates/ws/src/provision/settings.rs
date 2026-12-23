//! Claude Code's settings, `~/.claude/settings.json`: the person's file, with the repository's
//! two layers put into it (the phase 3 design, section 6).

use crate::core::json::{self, Json};

/// The three lists of permission rules: whose rule is whose is not decided by a layer winning.
const LISTS: [&str; 3] = ["allow", "ask", "deny"];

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
