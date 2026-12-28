//! What is said of a run that did not come to its end (`transaction`): why, what has become of the
//! settings by then, and what to do. No text made here has a value in it, a person's or the
//! repository's: files, kinds, places.

use std::fmt;
use std::path::Path;

use super::folder::{Extra, SOMEONE_ELSES};
use crate::core::json::Fault;

/// Where a person reads what to look at once an old file may have come back.
pub(super) const REVIEW: &str = "see \"After restoring settings\" in the README";

/// Whose command one is that is printed: Nushell and cmd do not have those of PowerShell.
pub(super) const IN_SHELL: &str = if cfg!(windows) { " in PowerShell" } else { "" };

/// Why the settings were not merged.
pub enum Why {
    Empty,
    WhiteSpace,
    Malformed(Fault),
    Changing,
    Link,
    SomeoneElses,
    /// A new file in its place would not have this.
    Extra(Extra),
    /// `~/.claude` leads to another directory now.
    DirectoryReplaced,
    Other(String),
}

/// What has become of the settings by then.
#[derive(Debug, Default, PartialEq, Eq)]
pub enum Fate {
    #[default]
    AsTheyWere,
    /// They are what this run was to write.
    Replaced,
    /// Nothing has their name; this file, if there is one, has what they were to become.
    Gone(Option<Box<Path>>),
    /// Something else is there, or it cannot be looked at.
    Unknown,
}

/// A run that failed. What fails in it says only why: what has become of the settings by then is
/// known from `Run::became`, which `Run::write` alone sets, and from where the paths lead then.
pub struct Failure {
    pub why: Why,
    pub settings: Fate,
    /// The copy that was made of what they were, where they may have been replaced. (Not that it
    /// is there: its directory may be another one by now.)
    pub copy: Option<Box<Path>>,
    pub notes: Box<[String]>,
    /// Nothing was to be merged.
    pub(super) is_comparison: bool,
    /// The settings' path.
    pub(super) file: Box<Path>,
}

/// A path as a command that is printed has it: for `sh`, or on Windows for PowerShell.
pub fn quoted(path: &Path) -> String {
    let path = path.display().to_string();
    let inside = if cfg!(windows) {
        // (Each of these ends a text for PowerShell, and is one in it where it stands twice.)
        let ends = ['\'', '\u{2018}', '\u{2019}', '\u{201a}', '\u{201b}'];
        ends.iter()
            .fold(path, |path, end| path.replace(*end, &format!("{end}{end}")))
    } else {
        path.replace('\'', r"'\''")
    };
    format!("'{inside}'")
}

impl From<String> for Why {
    fn from(why: String) -> Why {
        Why::Other(why)
    }
}

impl Why {
    /// For a sentence about something else than the settings.
    pub(super) fn text(self) -> String {
        match self {
            Why::Other(why) => why,
            _ => "the settings are in another directory now".to_owned(),
        }
    }
}

impl Failure {
    /// Of a run that has done nothing to the settings.
    pub(super) fn of(why: Why, file: &Path) -> Failure {
        Failure {
            why,
            settings: Fate::AsTheyWere,
            copy: None,
            notes: Box::default(),
            is_comparison: false,
            file: file.into(),
        }
    }
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (file, named) = (self.file.display(), quoted(&self.file));
        let recover = format!(
            "Close Claude Code and look at it again: if it has content now, run `ws \
             claude-settings`. If not, put a copy of your settings in its place, or delete it, and \
             then run that. Permission rules that the repository has dropped can come back with an \
             old file: {REVIEW}"
        );
        let lost = |what: &str, look: &str| {
            let what = format!("it has {what}, which it would not keep");
            let look =
                format!("`{look}`{IN_SHELL} shows it. What is to become of it is yours to decide");
            (what, look)
        };
        let (why, then) = match &self.why {
            Why::Empty => ("it is empty".to_owned(), recover),
            Why::WhiteSpace => ("there is only white space in it".into(), recover),
            Why::Malformed(fault) => (
                fault.to_string(),
                "Put that right, and run `ws claude-settings` again".into(),
            ),
            Why::Changing => (
                "it, or the record of whose permission rule is whose, kept changing".into(),
                "Run `ws claude-settings` again when no other program writes to either".into(),
            ),
            Why::Link => (
                "it is a link, which is not followed".into(),
                "What it leads to has the repository's settings only if you put them there".into(),
            ),
            Why::SomeoneElses => (
                "it belongs to another account".into(),
                format!(
                    "Look whose it is, and at what is in it, before anything else: `{}`{IN_SHELL}",
                    match cfg!(windows) {
                        true => format!("(Get-Acl -LiteralPath {named}).Owner"),
                        false => format!("ls -l {named}"),
                    }
                ),
            ),
            Why::Extra(Extra::Streams) => lost(
                "a named data stream (a download has one, Zone.Identifier)",
                &format!("Get-Item -LiteralPath {named} -Stream *"),
            ),
            Why::Extra(Extra::Label) => {
                lost("an integrity label of its own", &format!("icacls {named}"))
            }
            Why::Extra(Extra::Attributes) => {
                lost("an extended attribute", &format!("getfattr {named}"))
            }
            Why::Extra(Extra::AccessList) => lost(
                "an access list with an entry for somebody by name",
                &format!("getfacl {named}"),
            ),
            Why::DirectoryReplaced => (
                "its path did not lead to the same directory during the whole merge".into(),
                "Run `ws claude-settings` again".into(),
            ),
            Why::Other(why) => (
                format!("`ws claude-settings` stopped: {why}"),
                match (why.ends_with(SOMEONE_ELSES), cfg!(windows)) {
                    (false, _) => String::new(),
                    (_, true) => "Look whose it is before anything else: `Get-Acl -LiteralPath` \
                                  with that path, in PowerShell, shows it"
                        .into(),
                    (_, false) => "Look whose it is before anything else: `ls -ld` with that path \
                                   shows it"
                        .into(),
                },
            ),
        };
        let kept = self.copy.as_ref().map_or(String::new(), |copy| {
            // (Not that it is there: its directory may be another one by now.)
            format!(". A copy of what they were was made: {}", copy.display())
        });
        let fate = match &self.settings {
            _ if self.is_comparison => "Nothing was changed".to_owned(),
            // (Their mode can have been corrected by then, which is a note of its own.)
            Fate::AsTheyWere => "This run has left the contents of the settings as they were: it \
                                 has not updated the enforced settings and the guard hooks in them"
                .to_owned(),
            Fate::Replaced => format!("The new settings were put in their place{kept}"),
            Fate::Gone(Some(new)) => format!(
                "Nothing has the settings' name now. What they were to become is in {new}: \
                 `{moves} {from} {named}`{IN_SHELL} puts it there{kept}",
                new = new.display(),
                from = quoted(new),
                // (They replace nothing. A plain `mv` does, but for PowerShell's.)
                moves = match cfg!(windows) {
                    true => "Move-Item -LiteralPath",
                    false => "mv -n",
                },
            ),
            Fate::Gone(None) => format!("Nothing has the settings' name now{kept}"),
            Fate::Unknown => {
                format!("They may have been replaced: look at what is there{kept}")
            }
        };
        write!(f, "{file}: {why}. {fate}.")?;
        match then.is_empty() {
            true => Ok(()),
            false => write!(f, " {then}."),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// (PowerShell takes the four typographic ones for an apostrophe, and `sh` does not.)
    #[test]
    fn a_path_in_a_command_is_one_word() {
        let path = "a'b\u{2018}c\u{2019}d\u{201a}e\u{201b}f \u{201c}g";
        let expected = match cfg!(windows) {
            true => {
                "'a''b\u{2018}\u{2018}c\u{2019}\u{2019}d\u{201a}\u{201a}e\u{201b}\u{201b}f \u{201c}g'"
            }
            false => "'a'\\''b\u{2018}c\u{2019}d\u{201a}e\u{201b}f \u{201c}g'",
        };
        assert_eq!(quoted(Path::new(path)), expected);
    }

    /// (`mv` replaces what is there, also in Git Bash and Nushell. `Move-Item` does not, and no
    /// other shell than PowerShell has it.)
    #[test]
    fn the_command_that_is_given_is_one_that_replaces_nothing() {
        let failure = Failure {
            settings: Fate::Gone(Some(Path::new("new").into())),
            ..Failure::of(Why::Changing, Path::new("old"))
        };
        let said = failure.to_string();
        let command = match cfg!(windows) {
            true => "`Move-Item -LiteralPath 'new' 'old'`",
            false => "`mv -n 'new' 'old'`",
        };
        assert!(said.contains(command), "{said}");
    }

    /// (The path stands before it. Without one both commands show the directory one is in.)
    #[test]
    fn whose_a_directory_is_is_asked_of_its_path() {
        let why = Why::Other(format!("there {SOMEONE_ELSES}"));
        let said = Failure::of(why, Path::new("old")).to_string();
        let command = match cfg!(windows) {
            true => "`Get-Acl -LiteralPath` with that path, in PowerShell",
            false => "`ls -ld` with that path",
        };
        assert!(said.contains(command), "{said}");
    }
}
