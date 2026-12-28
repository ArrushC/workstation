//! Phase 3, stage 3.1a: `ws claude-settings`, from outside (`provision::settings`).
//!
//! **The merge** is held to the rules of the design's 6.1 by a table, and on Linux to the real
//! filter (`scripts/lib/claude-settings-merge.jq`, run by jq in a closed world) by that same
//! table and by 2,000 generated cases. The three permission lists are the one thing it leaves
//! alone: whose rule is whose is `rules`' to say (`provision_rules.rs`).
//!
//! No rule, name or value here is anyone's: all of it is made up.

#[path = "support/generate.rs"]
mod generate;
#[path = "support/worlds.rs"]
mod worlds;

use std::path::Path;

use generate::Generator;
use ws::core::json::{self, Json};
use ws::core::owned::OwnedDir;
use ws::provision::rules::Rule;
use ws::provision::settings::{Layers, layers, merge};

const SEED: u64 = 20_261_222;
const LISTS: [&str; 3] = ["allow", "ask", "deny"];

fn read(text: &str) -> Json {
    json::read(text).unwrap_or_else(|why| panic!("{why}: {text}"))
}

fn text(value: &Json) -> String {
    json::write_compact(value).unwrap()
}

/// `value` without the member `name`.
fn without(value: &Json, name: &str) -> Json {
    match value {
        Json::Object(members) => Json::Object(
            members
                .iter()
                .filter(|(member, _)| member != name)
                .cloned()
                .collect(),
        ),
        other => other.clone(),
    }
}

/// What the filter and the merge are compared by: everything but the three lists, and but
/// `permissions` itself where the live one is not an object (the design's 6.5: it is left).
#[cfg(unix)]
fn compared(result: &Json, live: &Json) -> Json {
    let Some(permissions) = result.get("permissions") else {
        return result.clone();
    };
    let replaced = !matches!(live.get("permissions"), None | Some(Json::Object(_)));
    let mut result = without(result, "permissions");
    if !replaced {
        let others = LISTS
            .iter()
            .fold(permissions.clone(), |held, list| without(&held, list));
        result.set("permissions", others);
    }
    result
}

/// How a row stands to the filter of today.
#[derive(Clone, Copy, PartialEq)]
enum Filter {
    Same,
    /// The design decides otherwise, and says so.
    #[cfg_attr(not(unix), allow(dead_code))]
    Differs,
}
use Filter::{Differs, Same};

/// The hooks of these rows: one of ours, as the enforced layer has it.
const OURS: &str =
    r#"{"matcher":"M","hooks":[{"type":"command","command":"\"$HOME/.claude/hooks/a.sh\""}]}"#;

/// Each rule of 6.1: name, seed, live, enforced, expected.
fn table() -> Vec<(&'static str, String, String, String, String, Filter)> {
    let row = |name, seed: &str, live: &str, enforced: &str, expected: &str, filter| {
        (
            name,
            seed.to_string(),
            live.to_string(),
            enforced.to_string(),
            expected.to_string(),
            filter,
        )
    };
    let hooks = |groups: &str| format!(r#"{{"hooks":{{"E":[{groups}]}}}}"#);
    // A live group with one hook of this command, and what becomes of it behind ours.
    let of = |command: &str| format!(r#"{{"hooks":[{{"command":{command}}}]}}"#);
    let kept = |name, live: &str| {
        row(
            name,
            "{}",
            &hooks(live),
            &hooks(OURS),
            &hooks(&format!("{OURS},{live}")),
            Same,
        )
    };
    let dropped =
        |name, live: &str| row(name, "{}", &hooks(live), &hooks(OURS), &hooks(OURS), Same);
    vec![
        row(
            "a live key wins over the seed",
            r#"{"a":1}"#,
            r#"{"a":2}"#,
            "{}",
            r#"{"a":2}"#,
            Same,
        ),
        row(
            "a seed key is added",
            r#"{"a":1}"#,
            r#"{"b":2}"#,
            "{}",
            r#"{"b":2,"a":1}"#,
            Same,
        ),
        row(
            "a live null wins over the seed",
            r#"{"a":1}"#,
            r#"{"a":null}"#,
            "{}",
            r#"{"a":null}"#,
            Same,
        ),
        row(
            "a live null wins over an object of the seed",
            r#"{"a":{"b":1}}"#,
            r#"{"a":null}"#,
            "{}",
            r#"{"a":null}"#,
            Same,
        ),
        row(
            "a seed key is added below",
            r#"{"a":{"b":1,"c":1}}"#,
            r#"{"a":{"c":2}}"#,
            "{}",
            r#"{"a":{"c":2,"b":1}}"#,
            Same,
        ),
        row(
            "an enforced leaf wins",
            "{}",
            r#"{"a":1,"b":2}"#,
            r#"{"a":3}"#,
            r#"{"a":3,"b":2}"#,
            Same,
        ),
        row(
            "an enforced null wins",
            "{}",
            r#"{"a":1}"#,
            r#"{"a":null}"#,
            r#"{"a":null}"#,
            Same,
        ),
        row(
            "an enforced leaf wins over the seed",
            r#"{"a":1}"#,
            "{}",
            r#"{"a":3}"#,
            r#"{"a":3}"#,
            Same,
        ),
        row(
            "objects merge key by key",
            "{}",
            r#"{"a":{"b":1,"c":{"d":2}}}"#,
            r#"{"a":{"c":{"e":3}}}"#,
            r#"{"a":{"b":1,"c":{"d":2,"e":3}}}"#,
            Same,
        ),
        row(
            "an enforced object replaces a leaf",
            "{}",
            r#"{"a":1}"#,
            r#"{"a":{"b":1}}"#,
            r#"{"a":{"b":1}}"#,
            Same,
        ),
        row(
            "an array is one leaf",
            "{}",
            r#"{"a":[1,2,3]}"#,
            r#"{"a":[4]}"#,
            r#"{"a":[4]}"#,
            Same,
        ),
        row(
            "a live-only hook event stays",
            "{}",
            r#"{"hooks":{"F":[{"hooks":[]}]}}"#,
            &hooks(OURS),
            &format!(r#"{{"hooks":{{"F":[{{"hooks":[]}}],"E":[{OURS}]}}}}"#),
            Same,
        ),
        kept(
            "enforced groups come first",
            r#"{"matcher":"X","hooks":[{"command":"other"}]}"#,
        ),
        dropped("an equal live group is dropped", OURS),
        dropped(
            "an equal live group is dropped, its members in another order",
            r#"{"hooks":[{"command":"\"$HOME/.claude/hooks/a.sh\"","type":"command"}],"matcher":"M"}"#,
        ),
        row(
            "an equal live group is dropped, though its command is no file of ours",
            "{}",
            &hooks(r#"{"hooks":[{"type":"t","command":"other"}]},{"hooks":[{"command":"other"}]}"#),
            &hooks(r#"{"hooks":[{"command":"other","type":"t"}]}"#),
            &hooks(r#"{"hooks":[{"command":"other","type":"t"}]},{"hooks":[{"command":"other"}]}"#),
            Same,
        ),
        dropped("ours by a full path", &of(r#""/h/.claude/hooks/x.sh""#)),
        dropped(
            "ours by a Windows path",
            &of(r#""C:\\Users\\x\\.claude\\hooks\\gone.cmd""#),
        ),
        dropped("ours by the notifier", &of(r#""$HOME/.claude/notify.sh""#)),
        dropped(
            "ours at a second place in the command",
            &of(r#""x/.claude/other && y/.claude/hooks/z""#),
        ),
        kept(
            "another tool's file under .claude",
            &of(r#""/h/.claude/helpers/tool.cjs""#),
        ),
        kept("no separator before .claude", &of(r#""my.claude/hooks/x""#)),
        kept("no separator after hooks", &of(r#""/h/.claude/hooks""#)),
        dropped(
            "a command that is a list holding one of our paths",
            &of(r#"["sh","/h/.claude/hooks/x.sh"]"#),
        ),
        kept(
            "a command that is a list of something else",
            &of(r#"["sh","x"]"#),
        ),
        kept(
            "a hook without a command",
            r#"{"hooks":[{"type":"prompt"}]}"#,
        ),
        row(
            "only our hook leaves a mixed group",
            "{}",
            &hooks(r#"{"hooks":[{"command":"/h/.claude/hooks/x"},{"command":"other"}]}"#),
            &hooks(OURS),
            &hooks(&format!(r#"{OURS},{{"hooks":[{{"command":"other"}}]}}"#)),
            Same,
        ),
        dropped(
            "a group that was empty goes",
            r#"{"matcher":"X","hooks":[]}"#,
        ),
        dropped(
            "a group that is not an object goes",
            r#""text",1,null,["x"]"#,
        ),
        kept(
            "a group whose hooks is not a list stays",
            r#"{"hooks":"text"}"#,
        ),
        kept("a group without hooks stays", r#"{"matcher":"X"}"#),
        kept(
            "an entry of hooks that is not an object stays",
            r#"{"hooks":["text",null,1]}"#,
        ),
        row(
            "a live event that is not a list gives the enforced one",
            "{}",
            r#"{"hooks":{"E":"text"}}"#,
            &hooks(OURS),
            &hooks(OURS),
            Same,
        ),
        row(
            "live hooks that are not an object give the enforced ones",
            "{}",
            r#"{"hooks":"text"}"#,
            &hooks(OURS),
            &hooks(OURS),
            Same,
        ),
        row(
            "live hooks that are null give the enforced ones",
            "{}",
            r#"{"hooks":null}"#,
            &hooks(OURS),
            &hooks(OURS),
            Same,
        ),
        row(
            "5 and 5.0 are two numbers here",
            "{}",
            &hooks(r#"{"n":5.0}"#),
            &hooks(r#"{"n":5}"#),
            &hooks(r#"{"n":5},{"n":5.0}"#),
            Differs,
        ),
        row(
            "the permission lists stay as they were, the other keys follow the rule",
            r#"{"permissions":{"mode":"s","more":1}}"#,
            r#"{"permissions":{"allow":["x"],"deny":"text","mode":"l","dirs":1}}"#,
            r#"{"permissions":{"allow":["y"],"ask":["z"],"deny":[],"dirs":2}}"#,
            r#"{"permissions":{"allow":["x"],"deny":"text","mode":"l","dirs":2,"more":1}}"#,
            Same,
        ),
        row(
            "a permission list of the seed is not added",
            r#"{"permissions":{"allow":["s"],"ask":["s"],"mode":"s"}}"#,
            r#"{"permissions":{"ask":["x"]}}"#,
            "{}",
            r#"{"permissions":{"ask":["x"],"mode":"s"}}"#,
            Same,
        ),
        row(
            "permissions that are not an object stay",
            r#"{"permissions":{"a":1}}"#,
            r#"{"permissions":"text"}"#,
            r#"{"permissions":{"allow":["y"],"b":1}}"#,
            r#"{"permissions":"text"}"#,
            Same,
        ),
    ]
}

#[test]
fn each_rule_of_the_merge() {
    for (name, seed, live, enforced, expected, _) in table() {
        let result = merge(&read(&seed), &read(&live), &read(&enforced));
        // As text: the order of the members counts too.
        assert_eq!(text(&result), text(&read(&expected)), "{name}");
    }
}

/// What the merge does with layers that no checkout has: the smallest example of each kind that
/// takes something of the person's away, or that a second run changes again. Whoever reads the
/// layers (`layers`, stage S4, and the gate) has to refuse them all before anything is written.
/// This shows that the examples are ones; it does not say that the merge is right with them.
#[test]
fn layers_that_must_never_reach_the_merge() {
    let theirs = r#"{"hooks":[{"command":"tool"}]}"#;
    let with_ours = r#"{"hooks":[{"command":"tool"},{"command":"/h/.claude/hooks/old.sh"}]}"#;
    let stop = |groups: &[&str]| format!(r#"{{"hooks":{{"Stop":[{}]}}}}"#, groups.join(","));
    let row = |name, seed: &str, live: &str, enforced: &str, once: &str, twice: &str| {
        let (seed, enforced) = (read(seed), read(enforced));
        let first = merge(&seed, &read(live), &enforced);
        assert!(first.same(&read(once)), "{name}: {}", text(&first));
        let second = merge(&seed, &first, &enforced);
        assert!(
            second.same(&read(twice)),
            "{name}, again: {}",
            text(&second)
        );
    };
    let live = r#"{"permissions":{"allow":["mine"],"deny":["mine too"]}}"#;
    let null = r#"{"permissions":null}"#;
    row("the person's rules go", "{}", live, null, null, null);
    let null = r#"{"hooks":null}"#;
    row(
        "the person's hooks go",
        "{}",
        &stop(&[theirs]),
        null,
        null,
        null,
    );
    let null = r#"{"env":null}"#;
    row(
        "the person's variables go",
        "{}",
        r#"{"env":{"MINE":"1"}}"#,
        null,
        null,
        null,
    );
    row(
        "an object in both layers and none in the file",
        r#"{"a":{"b":1}}"#,
        r#"{"a":null}"#,
        r#"{"a":{"c":2}}"#,
        r#"{"a":{"c":2}}"#,
        r#"{"a":{"b":1,"c":2}}"#,
    );
    row(
        "an enforced hook that is not known as ours",
        "{}",
        &stop(&[with_ours]),
        &stop(&[theirs]),
        &stop(&[theirs, theirs]),
        &stop(&[theirs]),
    );
}

/// A checkout with these texts as its two layers (`None`: there is no such file).
fn checkout(seed: Option<&str>, enforced: Option<&str>) -> OwnedDir {
    let made = OwnedDir::make("ws-layers-").unwrap();
    let claude = made.path().join("dotfiles/claude");
    std::fs::create_dir_all(&claude).unwrap();
    for (name, text) in [("seed", seed), ("enforced", enforced)] {
        if let Some(text) = text {
            std::fs::write(claude.join(format!("settings.{name}.json")), text).unwrap();
        }
    }
    made
}

/// Every kind of layer that must never reach the merge (the design's 4.4) is refused, and the
/// message names the file and the place.
#[test]
fn layers_that_are_refused() {
    let group = |hooks: &str| format!(r#"{{"hooks":{{"Stop":[{{"hooks":{hooks}}}]}}}}"#);
    let ours = r#"{"command":"\"$HOME/.claude/hooks/a.sh\""}"#;
    let refused = |seed: Option<&str>, enforced: Option<&str>, file: &str, place: &str| {
        let made = checkout(seed, enforced);
        let shown = format!("{seed:?} {enforced:?}");
        let Err(why) = layers(made.path()) else {
            panic!("accepted: {shown}")
        };
        let file = format!("settings.{file}.json");
        assert!(why.contains(&file) && why.contains(place), "{shown}: {why}");
    };
    for name in ["permissions", "hooks"] {
        for value in ["null", "[]", r#""text""#, "1", "true"] {
            let layer = format!(r#"{{"{name}":{value}}}"#);
            refused(Some("{}"), Some(&layer), "enforced", name);
            refused(Some(&layer), Some("{}"), "seed", name);
        }
    }
    for enforced in [
        r#"{"env":null}"#,
        r#"{"env":{"A":null}}"#,
        r#"{"env":{"A":[{"b":null}]}}"#,
    ] {
        refused(Some("{}"), Some(enforced), "enforced", "env");
    }
    let (b, c) = (r#"{"a":{"b":1}}"#, r#"{"a":{"c":2}}"#);
    refused(Some(b), Some(c), "seed", "`a`");
    refused(Some(c), Some(b), "seed", "`a`");
    refused(Some(r#"{"a":{}}"#), Some(r#"{"a":{}}"#), "seed", "`a`");
    // The merge takes no permission list from the seed: one there would be passed over in silence.
    for list in LISTS {
        let seed = format!(r#"{{"permissions":{{"{list}":["a"]}}}}"#);
        refused(Some(&seed), Some("{}"), "seed", "permission");
    }
    let tool = r#"{"command":"tool"}"#;
    for enforced in [
        group(&format!("[{tool}]")),
        group(&format!("[{ours},{tool}]")),
        group("[]"),
        group("{}"),
        group("[[]]"),
        group(r#"[{"command":"\"$HOME/.claude/helpers/a.sh\""}]"#),
        r#"{"hooks":{"Stop":[{"matcher":"Bash"}]}}"#.to_owned(),
        r#"{"hooks":{"Stop":["text"]}}"#.to_owned(),
        r#"{"hooks":{"Stop":{}}}"#.to_owned(),
    ] {
        refused(Some("{}"), Some(&enforced), "enforced", "hooks.Stop");
    }
    for list in LISTS {
        for value in [r#""text""#, "{}", r#"["a",1]"#, r#"[["a"]]"#] {
            let enforced = format!(r#"{{"permissions":{{"{list}":{value}}}}}"#);
            let place = format!("permissions.{list}");
            refused(Some("{}"), Some(&enforced), "enforced", &place);
        }
    }
    for text in [
        "",
        "[]",
        "null",
        "{",
        r#"{"a":1,"a":2}"#,
        "{} {}",
        "\u{feff}{}",
    ] {
        refused(Some("{}"), Some(text), "enforced", "");
        refused(Some(text), Some("{}"), "seed", "");
    }
    refused(Some("{}"), None, "enforced", "");
    refused(None, Some("{}"), "seed", "");
}

#[test]
fn layers_that_are_accepted() {
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let ours = layers(&repo).unwrap_or_else(|why| panic!("{why}"));
    let named = ours.lists.each_ref().map(Option::is_some);
    assert_eq!(named, [true, false, false]);
    let accepted = |seed: &str, enforced: &str| {
        let made = checkout(Some(seed), Some(enforced));
        layers(made.path()).unwrap_or_else(|why| panic!("{seed} {enforced}: {why}"))
    };
    accepted("{}", "{}");
    // (A seed's value stands where there is none: whatever it is, a second run finds it there.)
    accepted(r#"{"a":null,"b":{"c":1},"d":1}"#, r#"{"b":2,"d":{"e":[]}}"#);
    let lists = r#"{"permissions":{"ask":[],"deny":["x","y"],"defaultMode":"z"},"hooks":{}}"#;
    let made = accepted("{}", lists).lists;
    let texts = made.each_ref().map(|list| {
        let list = list.as_ref()?;
        Some(list.iter().map(Rule::text).collect::<Vec<_>>())
    });
    assert_eq!(texts, [None, Some(vec![]), Some(vec!["x", "y"])]);
}

/// With layers that are accepted, one merge settles the file: a second one changes nothing. And
/// another tool's hook goes from an event only with a group that is one of the layer's own.
#[test]
fn accepted_layers_are_merged_once() {
    let mut g = Generator(SEED);
    let (mut accepted, mut theirs) = (0, 0);
    for [seed, live, enforced] in generated() {
        // What was generated, with the shapes put right that would be refused nearly always.
        let enforced = sound(&mut g, enforced, &seed);
        let mut seed = sound(&mut g, seed, &Json::Null);
        if let Some(held) = seed.get("permissions") {
            let held = LISTS
                .iter()
                .fold(held.clone(), |held, name| without(&held, name));
            seed.set("permissions", held);
        }
        let Ok(layers) = Layers::new(seed, enforced) else {
            continue;
        };
        accepted += 1;
        let once = merge(&layers.seed, &live, &layers.enforced);
        let twice = merge(&layers.seed, &once, &layers.enforced);
        assert!(
            twice.same(&once),
            "{}\n{}\n{}",
            text(&live),
            text(&once),
            text(&twice)
        );
        for (event, group, hook) in hooks(&live) {
            let is_enforced = hooks(&layers.enforced).any(|(_, one, _)| one.same(group));
            let is_ours = hook.get("command").is_some_and(|command| {
                let command = text(command).replace("\\\\", "/");
                command.contains("/.claude/hooks/") || command.contains("/.claude/notify.sh")
            });
            let stays = hooks(&once).any(|(other, _, kept)| other == event && kept.same(hook));
            assert!(stays || is_enforced || is_ours, "{}", text(hook));
            theirs += usize::from(stays && !is_enforced && !is_ours);
        }
    }
    assert!(accepted > 1000 && theirs > 500, "{accepted} {theirs}");
}

/// Every hook of a file, with its event and its group.
fn hooks(file: &Json) -> impl Iterator<Item = (&str, &Json, &Json)> {
    fn items(value: Option<&Json>) -> &[Json] {
        match value {
            Some(Json::Array(items)) => items,
            _ => &[],
        }
    }
    let members = match file.get("hooks") {
        Some(Json::Object(members)) => members.as_slice(),
        _ => &[],
    };
    let members = members.iter();
    members.flat_map(|(event, groups)| {
        items(Some(groups)).iter().flat_map(move |group| {
            let hooks = items(group.get("hooks")).iter();
            hooks.map(move |hook| (event.as_str(), group, hook))
        })
    })
}

/// A generated layer without most of what `layers` refuses: no null in it, no object where
/// `other` has one, texts in its permission lists, and only hooks of ours.
fn sound(g: &mut Generator, layer: Json, other: &Json) -> Json {
    fn filled(value: Json) -> Json {
        match value {
            Json::Null => Json::Bool(true),
            Json::Array(items) => Json::Array(items.into_iter().map(filled).collect()),
            Json::Object(members) => {
                let members = members.into_iter();
                Json::Object(members.map(|(name, value)| (name, filled(value))).collect())
            }
            other => other,
        }
    }
    let Json::Object(mut members) = filled(layer) else {
        return Json::Object(vec![]);
    };
    members.retain(|(name, value)| {
        !matches!(
            (value, other.get(name)),
            (Json::Object(_), Some(Json::Object(_)))
        )
    });
    for (name, value) in &mut members {
        let Json::Object(held) = value else { continue };
        for (event, groups) in held {
            if name == "hooks" {
                let one = || {
                    let command = Json::text(*g.pick(&COMMANDS[..3]));
                    let hook = Json::Object(vec![("command".into(), command)]);
                    let hooks = ("hooks".into(), Json::Array(vec![hook]));
                    Json::Object(vec![hooks])
                };
                *groups = Json::Array(std::iter::repeat_with(one).take(2).collect());
            } else if name == "permissions" && LISTS.contains(&event.as_str()) {
                *groups = Json::Array(vec![Json::text("x"), Json::text("y")]);
            }
        }
    }
    Json::Object(members)
}

/// The events of `settings.enforced.json`, and one it does not name.
const EVENTS: [&str; 3] = ["PreToolUse", "Notification", "Stop"];
const COMMANDS: [&str; 7] = [
    "\"$HOME/.claude/hooks/guard.sh\"",
    "/h/.claude/hooks/gone.sh",
    "C:\\Users\\x\\.claude\\notify.sh",
    "/h/.claude/helpers/tool.cjs",
    "my.claude/hooks/x",
    "other-tool --flag",
    "",
];
const NAMES: [&str; 5] = ["a", "b", "model", "theme", "env"];

/// Any value, small: now and then what stands nowhere it belongs.
fn any(g: &mut Generator, depth: usize) -> Json {
    match g.below(if depth == 0 { 5 } else { 8 }) {
        0 => Json::Null,
        1 => Json::Bool(g.chance(50)),
        2 => Json::int(g.below(4) as i64),
        3 => Json::text(*g.pick(&["", "x", "é"])),
        4 => Json::Array((0..g.below(3)).map(|n| Json::int(n as i64)).collect()),
        _ => {
            let mut object = Json::Object(vec![]);
            for _ in 0..g.below(4) {
                let name = *g.pick(&NAMES);
                object.set(name, any(g, depth - 1));
            }
            object
        }
    }
}

/// `made`, or one time in twenty something else altogether.
fn mostly(g: &mut Generator, made: impl FnOnce(&mut Generator) -> Json) -> Json {
    if g.chance(5) { any(g, 1) } else { made(g) }
}

fn group(g: &mut Generator) -> Json {
    let mut group = Json::Object(vec![]);
    if g.chance(60) {
        group.set("matcher", Json::text(*g.pick(&["Bash", "Edit"])));
    }
    let hooks = mostly(g, |g| {
        let one = |g: &mut Generator| {
            mostly(g, |g| {
                let mut hook = Json::Object(vec![("type".into(), Json::text("command"))]);
                let command = Json::text(*g.pick(&COMMANDS));
                let command = if g.chance(10) {
                    Json::Array(vec![Json::text("sh"), command])
                } else {
                    command
                };
                hook.set("command", command);
                hook
            })
        };
        Json::Array((0..g.below(3)).map(|_| one(g)).collect())
    });
    group.set("hooks", hooks);
    group
}

fn layer(g: &mut Generator, live: bool) -> Json {
    let mut layer = any(g, 2);
    if !matches!(layer, Json::Object(_)) {
        layer = Json::Object(vec![]);
    }
    if g.chance(80) {
        let hooks = mostly(g, |g| {
            let mut hooks = Json::Object(vec![]);
            for event in EVENTS {
                if g.chance(60) {
                    let groups = (0..g.below(3)).map(|_| group(g)).collect();
                    let value = mostly(g, |_| Json::Array(groups));
                    hooks.set(event, value);
                }
            }
            hooks
        });
        layer.set("hooks", hooks);
    }
    if g.chance(70) {
        let made = |g: &mut Generator| {
            let mut permissions = Json::Object(vec![]);
            for name in LISTS.iter().chain(&["defaultMode", "more"]) {
                if g.chance(50) {
                    permissions.set(name, any(g, 1));
                }
            }
            permissions
        };
        let permissions = if live { mostly(g, made) } else { made(g) };
        layer.set("permissions", permissions);
    }
    layer
}

fn generated() -> Vec<[Json; 3]> {
    let mut g = Generator(SEED);
    (0..2000)
        .map(|_| {
            // Half of the time the live file has some of the enforced groups, as a host has.
            let (seed, mut live, enforced) = (
                layer(&mut g, false),
                layer(&mut g, true),
                layer(&mut g, false),
            );
            if let (Some(Json::Array(theirs)), Some(Json::Array(ours))) = (
                live.get("hooks").and_then(|hooks| hooks.get(EVENTS[0])),
                enforced.get("hooks").and_then(|hooks| hooks.get(EVENTS[0])),
            ) && g.chance(50)
            {
                let both = theirs.iter().chain(ours).cloned().collect();
                let mut hooks = live.get("hooks").unwrap().clone();
                hooks.set(EVENTS[0], Json::Array(both));
                live.set("hooks", hooks);
            }
            [seed, live, enforced]
        })
        .collect()
}

/// Every place `layer` has a value at (an object is gone into, an empty one is a place).
fn leaves<'a>(value: &'a Json, at: &mut Vec<&'a str>, found: &mut Vec<(Vec<&'a str>, &'a Json)>) {
    match value {
        Json::Object(members) if !members.is_empty() => {
            for (name, value) in members {
                at.push(name);
                leaves(value, at, found);
                at.pop();
            }
        }
        // (Of a document with nothing in it there is nothing to say.)
        value if !at.is_empty() => found.push((at.clone(), value)),
        _ => {}
    }
}

fn at<'a>(value: &'a Json, path: &[&str]) -> Option<&'a Json> {
    path.iter().try_fold(value, |value, name| value.get(name))
}

#[test]
fn the_result_always_holds_the_enforced_layer() {
    let mut events = 0;
    for [seed, live, enforced] in generated() {
        let result = merge(&seed, &live, &enforced);
        let left = !matches!(live.get("permissions"), None | Some(Json::Object(_)));
        let mut found = Vec::new();
        leaves(&enforced, &mut Vec::new(), &mut found);
        for (path, value) in found {
            let rules = path[0] == "permissions"
                && (left || path.get(1).is_some_and(|name| LISTS.contains(name)));
            // (A hook event that is a list is looked at below, an empty object only merges.)
            let event = path[0] == "hooks" && matches!(value, Json::Array(_)) && path.len() == 2;
            if rules || event || matches!(value, Json::Object(_)) {
                continue;
            }
            assert!(
                at(&result, &path).is_some_and(|held| held.same(value)),
                "{path:?} of\n{}\nis not in\n{}",
                text(&enforced),
                text(&result)
            );
        }
        if let Some(Json::Object(ours)) = enforced.get("hooks") {
            for (event, groups) in ours {
                let Json::Array(groups) = groups else {
                    continue;
                };
                let Some(Json::Array(held)) = at(&result, &["hooks", event]) else {
                    panic!("no {event}");
                };
                assert!(
                    held.len() >= groups.len() && held.iter().zip(groups).all(|(a, b)| a.same(b))
                );
                events += 1;
            }
        }
    }
    assert!(events > 1000, "{events}");
}

#[test]
fn every_live_key_the_enforced_layer_does_not_name_survives() {
    let mut survived = 0;
    for [seed, live, enforced] in generated() {
        let result = merge(&seed, &live, &enforced);
        let mut found = Vec::new();
        leaves(&live, &mut Vec::new(), &mut found);
        for (path, value) in found {
            // Named, or something above it is a leaf there, or the other way round.
            let rule =
                path[0] == "permissions" && path.get(1).is_some_and(|name| LISTS.contains(name));
            let named = (1..=path.len()).any(|n| {
                at(&enforced, &path[..n])
                    .is_some_and(|v| n == path.len() || !matches!(v, Json::Object(_)))
            });
            if (named && !rule) || matches!(value, Json::Object(_)) {
                continue;
            }
            assert!(
                at(&result, &path).is_some_and(|held| held == value),
                "{path:?} of\n{}\nis not in\n{}",
                text(&live),
                text(&result)
            );
            survived += 1;
        }
    }
    assert!(survived > 3000, "{survived}");
}

/// The filter of today, run by the system's own jq in a closed world, on one document for
/// each case: `[seed, live, enforced]`. (jq is started by a line of ours in the place of the
/// old script: a world starts no real program but an interpreter.)
#[cfg(unix)]
fn filtered(name: &str, cases: &[[Json; 3]]) -> Vec<Json> {
    let world = worlds::World::provisioning(name, "a", &|_| {});
    let script = "lib/claude-settings-merge.sh";
    world.write(
        &format!("home/.config/mise/scripts/{script}"),
        "here=\"${BASH_SOURCE[0]%/*}\"\nexec jq -c -f \"$here/claude-settings-merge.jq\" \"$here/cases.json\"\n",
    );
    let input: String = cases
        .iter()
        .map(|case| text(&Json::Array(case.to_vec())) + "\n")
        .collect();
    world.write("home/.config/mise/scripts/lib/cases.json", &input);
    world.real("jq");
    let seen = world.old_script(std::path::Path::new("/usr/bin/bash"), script, &[]);
    assert_eq!((seen.code, seen.err.as_str()), (0, ""));
    let results: Vec<Json> = seen.out.lines().map(read).collect();
    assert_eq!(results.len(), cases.len());
    results
}

#[cfg(unix)]
#[test]
fn the_merge_is_the_filters() {
    let cases = generated();
    let results = filtered("merge-generated", &cases);
    for ([seed, live, enforced], filter) in cases.iter().zip(&results) {
        let result = merge(seed, live, enforced);
        assert!(
            compared(&result, live).same(&compared(filter, live)),
            "seed {}\nlive {}\nenforced {}\nws {}\njq {}",
            text(seed),
            text(live),
            text(enforced),
            text(&result),
            text(filter)
        );
    }
}

#[cfg(unix)]
#[test]
fn each_rule_of_the_merge_is_the_filters() {
    let table = table();
    let cases: Vec<[Json; 3]> = table
        .iter()
        .map(|(_, seed, live, enforced, ..)| [read(seed), read(live), read(enforced)])
        .collect();
    let results = filtered("merge-table", &cases);
    for ((name, _, _, _, expected, stands), (case, filter)) in
        table.iter().zip(cases.iter().zip(&results))
    {
        let same = compared(&read(expected), &case[1]).same(&compared(filter, &case[1]));
        assert_eq!(same, *stands == Same, "{name}: jq gives {}", text(filter));
    }
}
