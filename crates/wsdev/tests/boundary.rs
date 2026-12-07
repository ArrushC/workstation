//! The production build boundary (`wsdev::boundary`): the real checkout keeps it, and each
//! way out of it that the guard knows is refused by name, on a scratch copy of the layout.
//!
//! A regression safeguard, not a proof: see the module's own header.

use std::path::{Path, PathBuf};

use wsdev::boundary::{EMBEDDED_HOOKS, violations};

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap()
}

/// A checkout with the layout the rule describes and nothing else.
struct Tree {
    root: PathBuf,
}

impl Tree {
    fn new(name: &str) -> Tree {
        let root = std::env::temp_dir().join(format!(
            "wsdev-boundary-{}-{}-{name}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.subsec_nanos())
        ));
        let _ = std::fs::remove_dir_all(&root);
        let tree = Tree { root };
        let embeds: String = EMBEDDED_HOOKS
            .iter()
            .enumerate()
            .map(|(i, name)| format!("const H{i}: &str = include_str!(\"hooks/{name}\");\n"))
            .collect();
        tree.write("crates/ws/src/checkrepo.rs", &embeds);
        tree.write(
            "crates/ws/src/lib.rs",
            "pub mod checkrepo;\npub mod dotfiles;\n",
        );
        tree.write("crates/ws/src/dotfiles/mod.rs", "pub mod model;\n");
        tree.write("crates/ws/src/dotfiles/model.rs", "pub fn f() {}\n");
        for name in EMBEDDED_HOOKS {
            tree.write(&format!("crates/ws/src/hooks/{name}"), "hook\n");
        }
        tree.write("crates/ws/build.rs", "fn main() {}\n");
        tree.write(
            "crates/ws/Cargo.toml",
            "[package]\nname = \"ws\"\n\n[[bin]]\nname = \"wsfake\"\npath = \"tests/support/wsfake.rs\"\n\n[[bin]]\nname = \"wsstore\"\npath = \"tests/support/wsstore.rs\"\n",
        );
        tree.write("Cargo.toml", "[workspace]\nmembers = [\"crates/ws\"]\n");
        tree.write(
            ".cargo/config.toml",
            "[build]\ntarget-dir = \"crates/target\"\n",
        );
        tree.write("crates/ws/tests/fixtures/data.json", "{}\n");
        tree.write("crates/ws/tests/support/extra.rs", "pub fn g() {}\n");
        tree
    }

    fn write(&self, path: &str, text: &str) {
        let file = self.root.join(path);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, text).unwrap();
    }

    fn append(&self, path: &str, text: &str) {
        let file = self.root.join(path);
        let mut all = std::fs::read_to_string(&file).unwrap();
        all.push_str(text);
        std::fs::write(file, all).unwrap();
    }

    /// The one finding this tree has, which must mention `want`.
    fn refused(&self, want: &str) {
        let found = violations(&self.root);
        assert_eq!(found.len(), 1, "{found:#?}");
        assert!(found[0].contains(want), "wanted {want:?} in {found:#?}");
    }
}

impl Drop for Tree {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

#[test]
fn the_real_checkout_keeps_the_boundary() {
    let found = violations(&repo());
    assert!(found.is_empty(), "{found:#?}");
}

#[test]
fn the_scratch_layout_is_clean_and_an_include_inside_the_source_is_allowed() {
    let tree = Tree::new("clean");
    assert_eq!(violations(&tree.root), Vec::<String>::new());
    // From a subdirectory, up and across but never out; and on several lines.
    tree.append(
        "crates/ws/src/dotfiles/model.rs",
        "const A: &str = include_str!(\"../hooks/dotfiles-baseline\");\nconst B: &[u8] = include_bytes!(\n    \"./model.rs\"\n);\n#[path = \"model.rs\"]\nmod again;\n",
    );
    assert_eq!(violations(&tree.root), Vec::<String>::new());
    // Prose about the macros is not a use of them.
    tree.append(
        "crates/ws/src/lib.rs",
        "// never include_str!(\"../tests/x\") here\n/// nor include!(concat!(a, b))\n",
    );
    assert_eq!(violations(&tree.root), Vec::<String>::new());
}

#[test]
fn an_include_from_the_tests_directory_is_refused() {
    let tree = Tree::new("tests-fixture");
    tree.append(
        "crates/ws/src/lib.rs",
        "const X: &str = include_str!(\"../tests/fixtures/data.json\");\n",
    );
    tree.refused("crates/ws/src/lib.rs:3: include_str!(\"../tests/fixtures/data.json\") leaves crates/ws/src");
}

#[test]
fn a_path_that_leaves_the_source_and_comes_back_is_refused() {
    let tree = Tree::new("round-trip");
    tree.append(
        "crates/ws/src/lib.rs",
        "const X: &str = include_str!(\"../src/hooks/dotfiles-baseline\");\n",
    );
    tree.refused("leaves crates/ws/src");
}

#[test]
fn an_absolute_path_is_refused() {
    let tree = Tree::new("absolute");
    tree.append(
        "crates/ws/src/lib.rs",
        "const X: &[u8] = include_bytes!(\"/etc/hostname\");\n",
    );
    tree.refused("is not a relative path");
    let tree = Tree::new("drive");
    tree.append(
        "crates/ws/src/lib.rs",
        "const X: &[u8] = include_bytes!(\"C:/x\");\n",
    );
    tree.refused("is not a relative path");
}

#[test]
fn a_constructed_path_is_refused_even_when_it_would_resolve_inside() {
    for (name, line) in [
        (
            "concat",
            "const X: &str = include_str!(concat!(\"hooks/\", \"dotfiles-baseline\"));\n",
        ),
        (
            "env",
            "const X: &[u8] = include_bytes!(env!(\"WS_SOMETHING\"));\n",
        ),
        (
            "manifest-dir",
            "const X: &str = include_str!(concat!(env!(\"CARGO_MANIFEST_DIR\"), \"/src/hooks/dotfiles-baseline\"));\n",
        ),
        ("constant", "const X: &str = include_str!(PATH);\n"),
        (
            "generated",
            "include!(concat!(env!(\"OUT_DIR\"), \"/generated.rs\"));\n",
        ),
        (
            "escape",
            "const X: &str = include_str!(\"hooks\\u{2f}dotfiles-baseline\");\n",
        ),
    ] {
        let tree = Tree::new(name);
        tree.append("crates/ws/src/lib.rs", line);
        tree.refused("built, not written as one string literal");
    }
}

#[test]
fn a_module_path_outside_the_source_is_refused() {
    let tree = Tree::new("path-attribute");
    tree.append(
        "crates/ws/src/lib.rs",
        "#[path = \"../tests/support/extra.rs\"]\nmod extra;\n",
    );
    tree.refused("#[path = \"../tests/support/extra.rs\"] leaves crates/ws/src");
    let tree = Tree::new("path-cfg-attr");
    tree.append(
        "crates/ws/src/lib.rs",
        "#[cfg_attr(test, path = \"../tests/support/extra.rs\")]\nmod extra;\n",
    );
    tree.refused("a #[path] attribute that is not");
}

/// A `path` inside an attribute that rustfmt has wrapped over several lines is still seen.
#[test]
fn a_module_path_in_a_wrapped_attribute_is_refused() {
    let tree = Tree::new("path-wrapped");
    tree.append(
        "crates/ws/src/lib.rs",
        "#[cfg_attr(\n    all(windows, not(test)),\n    path = \"../tests/support/extra.rs\"\n)]\nmod extra;\n",
    );
    tree.refused("crates/ws/src/lib.rs:3: a #[path] attribute that is not");
    // An ordinary assignment to something called `path` is not an attribute.
    let tree = Tree::new("path-variable");
    tree.append(
        "crates/ws/src/lib.rs",
        "pub fn f() {\n    let path = \"../tests/support/extra.rs\";\n    let _ = path;\n}\n",
    );
    assert_eq!(violations(&tree.root), Vec::<String>::new());
}

/// Code brought in with `include!` must be a `.rs` file, so that it is read here too.
#[test]
fn included_code_must_be_a_source_file_this_guard_reads() {
    let tree = Tree::new("include-inc");
    tree.write(
        "crates/ws/src/generated.inc",
        "const X: &str = include_str!(\"../tests/fixtures/data.json\");\n",
    );
    tree.append("crates/ws/src/lib.rs", "include!(\"generated.inc\");\n");
    tree.refused("include!(\"generated.inc\") is code from a file that is not .rs");
    // As a .rs file it is read, and what it does is seen.
    let tree = Tree::new("include-rs");
    tree.write(
        "crates/ws/src/generated.rs",
        "const X: &str = include_str!(\"../tests/fixtures/data.json\");\n",
    );
    tree.append("crates/ws/src/lib.rs", "include!(\"generated.rs\");\n");
    tree.refused(
        "crates/ws/src/generated.rs:1: include_str!(\"../tests/fixtures/data.json\") leaves",
    );
}

/// However the macro is spaced or qualified, it is the macro.
#[test]
fn the_macro_is_found_however_it_is_written() {
    for (name, line) in [
        (
            "spaced",
            "const X: &str = include_str !(\"../tests/fixtures/data.json\");\n",
        ),
        (
            "spaced-bracket",
            "const X: &str = include_str!  (\"../tests/fixtures/data.json\");\n",
        ),
        (
            "qualified",
            "const X: &str = std::include_str!(\"../tests/fixtures/data.json\");\n",
        ),
        (
            "core",
            "const X: &[u8] = core::include_bytes!(\"../tests/fixtures/data.json\");\n",
        ),
        (
            "square",
            "const X: &str = include_str![\"../tests/fixtures/data.json\"];\n",
        ),
    ] {
        let tree = Tree::new(name);
        tree.append("crates/ws/src/lib.rs", line);
        tree.refused("leaves crates/ws/src");
    }
    // A name that merely contains one is something else.
    let tree = Tree::new("other-macro");
    tree.append(
        "crates/ws/src/lib.rs",
        "macro_rules! my_include { ($x:expr) => {}; }\nmy_include!(\"../tests/x\");\nfn include_all() {}\n",
    );
    assert_eq!(violations(&tree.root), Vec::<String>::new());
}

#[test]
fn a_name_that_does_not_exist_is_refused() {
    let tree = Tree::new("missing");
    tree.append(
        "crates/ws/src/lib.rs",
        "const X: &str = include_str!(\"hooks/no-such-file\");\n",
    );
    tree.refused("names a file that does not exist");
}

#[cfg(unix)]
#[test]
fn a_symbolic_link_under_the_source_is_refused_included_or_not() {
    let tree = Tree::new("link");
    std::os::unix::fs::symlink(
        tree.root.join("crates/ws/tests/fixtures/data.json"),
        tree.root.join("crates/ws/src/hooks/data.json"),
    )
    .unwrap();
    tree.refused("crates/ws/src/hooks/data.json: a symbolic link inside crates/ws/src");
    // And a linked directory is not walked into as though it were source.
    let tree = Tree::new("linked-dir");
    std::os::unix::fs::symlink(
        tree.root.join("crates/ws/tests/support"),
        tree.root.join("crates/ws/src/support"),
    )
    .unwrap();
    tree.refused("crates/ws/src/support: a symbolic link inside crates/ws/src");
}

#[test]
fn the_build_script_may_not_name_tests_or_include_anything() {
    let tree = Tree::new("build-tests");
    tree.write(
        "crates/ws/build.rs",
        "fn main() {\n    println!(\"cargo:rerun-if-changed=tests/fixtures\");\n}\n",
    );
    tree.refused("crates/ws/build.rs:2: the build script names `tests`");
    let tree = Tree::new("build-include");
    tree.write(
        "crates/ws/build.rs",
        "const X: &str = include_str!(\"src/hooks/dotfiles-baseline\");\nfn main() {}\n",
    );
    tree.refused("crates/ws/build.rs:1: include_str! in the build script");
    let tree = Tree::new("build-path");
    tree.write(
        "crates/ws/build.rs",
        "#[path = \"../wsdev/src/release.rs\"]\nmod release;\nfn main() {}\n",
    );
    tree.refused("crates/ws/build.rs:1: a #[path] attribute in the build script");
}

/// A path dependency or a target outside `src` would make another directory part of the
/// program without its being a release input.
#[test]
fn a_cargo_file_may_not_point_the_package_at_another_directory() {
    let tree = Tree::new("path-dependency");
    tree.append(
        "crates/ws/Cargo.toml",
        "\n[dependencies]\nwscore = { path = \"../wscore\" }\n",
    );
    tree.refused("crates/ws/Cargo.toml:13: a path outside src");
    let tree = Tree::new("lib-path");
    tree.append(
        "crates/ws/Cargo.toml",
        "\n[lib]\npath = \"../shared/lib.rs\"\n",
    );
    tree.refused("crates/ws/Cargo.toml:13: a path outside src");
    let tree = Tree::new("workspace-path");
    tree.append(
        "Cargo.toml",
        "\n[patch.crates-io]\nanyhow = { path = \"vendor/anyhow\" }\n",
    );
    tree.refused("Cargo.toml:5: a path");
    // Targets in src, the build script and the two support programs are what there is.
    let tree = Tree::new("ordinary-paths");
    tree.append(
        "crates/ws/Cargo.toml",
        "\n[lib]\npath = \"src/lib.rs\"\n\n[[bin]]\nname = \"ws\"\npath = \"src/main.rs\"\n",
    );
    assert_eq!(violations(&tree.root), Vec::<String>::new());
}

#[test]
fn a_cargo_file_may_name_only_the_two_test_support_programs_under_tests() {
    let tree = Tree::new("manifest");
    tree.append(
        "crates/ws/Cargo.toml",
        "\n[[bin]]\nname = \"third\"\npath = \"tests/support/extra.rs\"\n",
    );
    tree.refused("crates/ws/Cargo.toml:14: names a path under `tests`");
    let tree = Tree::new("workspace-manifest");
    tree.append("Cargo.toml", "exclude = [\"crates/ws/tests/fixtures\"]\n");
    tree.refused("Cargo.toml:3: names a path under `tests`");
    let tree = Tree::new("cargo-config");
    tree.append(
        ".cargo/config.toml",
        "[env]\nWS_FIXTURES = { value = \"crates/ws/tests/fixtures\", relative = true }\n",
    );
    tree.refused(".cargo/config.toml:4: names a path under `tests`");
}

#[test]
fn the_embedded_hooks_must_be_there_and_be_what_the_gate_embeds() {
    let tree = Tree::new("hook-gone");
    std::fs::remove_file(
        tree.root
            .join("crates/ws/src/hooks/dotfiles-snapshot.today"),
    )
    .unwrap();
    let found = violations(&tree.root);
    assert!(
        found
            .iter()
            .any(|f| f.contains("crates/ws/src/hooks/dotfiles-snapshot.today is missing")),
        "{found:#?}"
    );
    let tree = Tree::new("hook-not-embedded");
    tree.write("crates/ws/src/checkrepo.rs", "// nothing embedded\n");
    let found = violations(&tree.root);
    assert_eq!(found.len(), EMBEDDED_HOOKS.len(), "{found:#?}");
    assert!(found[0].contains("does not embed hooks/"), "{found:#?}");
}
