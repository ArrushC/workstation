//! What a record says of where and when it was made: the seven members the Python writes
//! first, in its order (`cwd`, `host`, `platform`, `revision`, `branch`, `dirty`,
//! `started`).
//!
//! - `cwd`: the directory, resolved as the Python's `Path.resolve` resolves it.
//! - `host`: the Python's `platform.node()`, which is `socket.gethostname()`: on Unix the C
//!   library's `gethostname`; on Windows `GetComputerNameExW` asked for the physical DNS
//!   host name, which is CPython's own call (`Modules/socketmodule.c`). The bytes must be
//!   the Python's: while `ws resume` is Python it compares a record's `host` with its own
//!   to decide whether the run can still be running here. Measured equal on the owner's
//!   three hosts (phase 2 evidence, "Stage 2.5, step 0").
//! - `platform`: the native description (the owner's decision H2): what the Python's
//!   `platform.platform()` says without the part that describes the Python interpreter's
//!   own C library (`-with-glibc2.34`), which this program does not have. Linux:
//!   `<system>-<release>-<machine>`; Windows: `Windows-<release>-<version>-<service
//!   pack>`, as the Python writes it. `bench compare` knows the difference (`same_platform`).
//! - `revision`, `branch`, `dirty`: `git -C <cwd>` asked three things, five seconds each;
//!   empty, empty and false when git cannot answer.
//! - `started`: UTC, to the second.
//!
//! Text that is not Unicode is not written into a record: a directory, a host name or a
//! platform that is not is refused before anything is made (decision N.1).

use std::path::Path;
use std::process::Command;
use std::time::Duration;

use crate::core::json::Json;
use crate::palette::catalog::run_within;
use crate::workspace::discover;

/// How long each question put to git may take.
const GIT_LIMIT: Duration = Duration::from_secs(5);

/// The members that say where: the directory, this host's name and its platform. Asked
/// before anything is made, so that a directory or name that is not Unicode is refused
/// with nothing made (decision N.1).
pub struct Place {
    dir: String,
    host: String,
    platform: String,
}

pub fn place(cwd: &Path) -> Result<Place, String> {
    let resolved = discover::resolve(cwd).unwrap_or_else(|| discover::resolve_loosely(cwd));
    let Some(dir) = resolved.to_str() else {
        return Err(format!(
            "the working directory is not Unicode, and a record holds only text that is: {}",
            resolved.display()
        ));
    };
    Ok(Place {
        dir: dir.to_string(),
        host: host()?,
        platform: platform()?,
    })
}

/// The seven members, or why they cannot be written: `place`, then git asked (after the
/// record's directory is made, as the Python asked it).
pub fn here(cwd: &Path) -> Result<Vec<(String, Json)>, String> {
    Ok(with_git(place(cwd)?, cwd))
}

/// The seven members of a `place` made before, git asked now.
pub fn with_git(place: Place, cwd: &Path) -> Vec<(String, Json)> {
    let Place {
        dir,
        host,
        platform,
    } = place;
    let git = |args: &[&str]| -> String {
        let mut command = Command::new("git");
        command.arg("-C").arg(cwd).args(args);
        let ran = run_within(command, "git", GIT_LIMIT);
        if ran.code == 0 {
            ran.out.trim().to_string()
        } else {
            String::new()
        }
    };
    let revision = git(&["rev-parse", "HEAD"]);
    let branch = git(&["branch", "--show-current"]);
    let dirty = !git(&["status", "--porcelain"]).is_empty();
    vec![
        ("cwd".into(), Json::text(dir)),
        ("host".into(), Json::text(host)),
        ("platform".into(), Json::text(platform)),
        ("revision".into(), Json::text(revision)),
        ("branch".into(), Json::text(branch)),
        ("dirty".into(), Json::Bool(dirty)),
        ("started".into(), Json::text(crate::core::time::now_iso())),
    ]
}

/// This host's name, as the Python's `platform.node()` gives it.
pub fn host() -> Result<String, String> {
    os::host()
}

/// This host's platform, natively described (see the module's description).
pub fn platform() -> Result<String, String> {
    os::platform()
}

/// The Python's `platform._platform`: the parts joined by `-`, characters a file name
/// cannot hold made `-` (a space `_`), `unknown` taken out, `--` folded, no `-` at the end.
pub fn platform_string(parts: &[&str]) -> String {
    let mut out = parts
        .iter()
        .map(|part| part.trim())
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("-");
    out = out.replace(' ', "_");
    for c in ['/', '\\', ':', ';', '"', '(', ')'] {
        out = out.replace(c, "-");
    }
    out = out.replace("unknown", "");
    loop {
        let folded = out.replace("--", "-");
        if folded == out {
            break;
        }
        out = folded;
    }
    while out.ends_with('-') {
        out.pop();
    }
    out
}

/// Whether two `platform` members describe the same platform. Equal strings do. Otherwise
/// one recognised difference is set aside, and only where a record written by the Python
/// is compared with one written natively: the Python's `-with-glibc<version>` (the C
/// library of the interpreter that wrote it), at the end of the legacy string, when what
/// is before it is exactly the native one. The answer says whether that was done, so a
/// comparison can say so. A real difference (system, release, machine, host) is never
/// set aside, nor are two legacy strings that differ only in that suffix: both are the
/// Python's, and the difference is theirs.
pub fn same_platform(a: &str, b: &str) -> Option<SamePlatform> {
    if a == b {
        return Some(SamePlatform::Exactly);
    }
    let legacy_of = |legacy: &str, native: &str| {
        legacy
            .strip_prefix(native)
            .and_then(|rest| rest.strip_prefix("-with-glibc"))
            .is_some_and(|version| {
                !version.is_empty()
                    && version
                        .split('.')
                        .all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()))
            })
            && !native.contains("-with-")
    };
    (legacy_of(a, b) || legacy_of(b, a)).then_some(SamePlatform::BesideTheLibcSuffix)
}

#[derive(Debug, PartialEq, Eq)]
pub enum SamePlatform {
    Exactly,
    /// The same once the Python's description of its own C library is set aside.
    BesideTheLibcSuffix,
}

#[cfg(unix)]
mod os {
    use std::ffi::CStr;

    fn text(field: &[libc::c_char], what: &str) -> Result<String, String> {
        // SAFETY: the system fills these fields with a NUL-terminated string within them.
        let raw = unsafe { CStr::from_ptr(field.as_ptr()) };
        raw.to_str()
            .map(str::to_string)
            .map_err(|_| format!("this host's {what} is not Unicode"))
    }

    pub fn host() -> Result<String, String> {
        let mut buffer = [0 as libc::c_char; 256];
        // SAFETY: the buffer and its length; the last byte is kept NUL below.
        let done = unsafe { libc::gethostname(buffer.as_mut_ptr(), buffer.len() - 1) };
        if done != 0 {
            return Err(format!(
                "this host's name cannot be read: {}",
                std::io::Error::last_os_error()
            ));
        }
        text(&buffer, "name")
    }

    pub fn platform() -> Result<String, String> {
        // SAFETY: a zeroed struct the call fills.
        let mut names: libc::utsname = unsafe { std::mem::zeroed() };
        // SAFETY: as above.
        if unsafe { libc::uname(&mut names) } != 0 {
            return Err(format!(
                "this host's system cannot be read: {}",
                std::io::Error::last_os_error()
            ));
        }
        let system = text(&names.sysname, "system name")?;
        let release = text(&names.release, "release")?;
        let machine = text(&names.machine, "machine")?;
        Ok(super::platform_string(&[&system, &release, &machine]))
    }
}

#[cfg(windows)]
mod os {
    /// `ComputerNamePhysicalDnsHostname`.
    const PHYSICAL_DNS_HOSTNAME: i32 = 5;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetComputerNameExW(format: i32, buffer: *mut u16, size: *mut u32) -> i32;
    }

    #[link(name = "ntdll")]
    unsafe extern "system" {
        fn RtlGetVersion(info: *mut VersionInfo) -> i32;
    }

    /// `OSVERSIONINFOEXW`.
    #[repr(C)]
    struct VersionInfo {
        size: u32,
        major: u32,
        minor: u32,
        build: u32,
        platform_id: u32,
        csd_version: [u16; 128],
        service_pack_major: u16,
        service_pack_minor: u16,
        suite_mask: u16,
        product_type: u8,
        reserved: u8,
    }

    pub fn host() -> Result<String, String> {
        let mut size: u32 = 0;
        // SAFETY: asked for the size first, with no buffer.
        unsafe { GetComputerNameExW(PHYSICAL_DNS_HOSTNAME, std::ptr::null_mut(), &mut size) };
        let mut buffer = vec![0u16; size.max(1) as usize];
        // SAFETY: a buffer of the size the system asked for.
        let done =
            unsafe { GetComputerNameExW(PHYSICAL_DNS_HOSTNAME, buffer.as_mut_ptr(), &mut size) };
        if done == 0 {
            return Err(format!(
                "this host's name cannot be read: {}",
                std::io::Error::last_os_error()
            ));
        }
        String::from_utf16(&buffer[..size as usize])
            .map_err(|_| "this host's name is not Unicode".to_string())
    }

    pub fn platform() -> Result<String, String> {
        // SAFETY: a zeroed struct with its size set, which the call fills.
        let mut info: VersionInfo = unsafe { std::mem::zeroed() };
        info.size = std::mem::size_of::<VersionInfo>() as u32;
        // SAFETY: as above.
        if unsafe { RtlGetVersion(&mut info) } != 0 {
            return Err("this host's Windows version cannot be read".to_string());
        }
        Ok(super::windows_platform(
            (info.major, info.minor, info.build),
            info.product_type == 1,
            info.service_pack_major,
            info.service_pack_minor,
        ))
    }
}

/// The Python's `Windows-<release>-<version>-<csd>` for a version, as its `win32_ver`
/// names releases (its tables, `_WIN32_CLIENT_RELEASES` and `_WIN32_SERVER_RELEASES`, of
/// Python 3.14) and service packs.
pub fn windows_platform(
    version: (u32, u32, u32),
    client: bool,
    service_pack_major: u16,
    service_pack_minor: u16,
) -> String {
    const CLIENT: &[((u32, u32, u32), &str)] = &[
        ((10, 1, 0), "post11"),
        ((10, 0, 22000), "11"),
        ((6, 4, 0), "10"),
        ((6, 3, 0), "8.1"),
        ((6, 2, 0), "8"),
        ((6, 1, 0), "7"),
        ((6, 0, 0), "Vista"),
        ((5, 2, 3790), "XP64"),
        ((5, 2, 0), "XPMedia"),
        ((5, 1, 0), "XP"),
        ((5, 0, 0), "2000"),
    ];
    const SERVER: &[((u32, u32, u32), &str)] = &[
        ((10, 1, 0), "post2025Server"),
        ((10, 0, 26100), "2025Server"),
        ((10, 0, 20348), "2022Server"),
        ((10, 0, 17763), "2019Server"),
        ((6, 4, 0), "2016Server"),
        ((6, 3, 0), "2012ServerR2"),
        ((6, 2, 0), "2012Server"),
        ((6, 1, 0), "2008ServerR2"),
        ((6, 0, 0), "2008Server"),
        ((5, 2, 0), "2003Server"),
        ((5, 0, 0), "2000Server"),
    ];
    let releases = if client { CLIENT } else { SERVER };
    let release = releases
        .iter()
        .find(|(at, _)| *at <= version)
        .map_or("", |(_, name)| name);
    let (major, minor, build) = version;
    let csd = if service_pack_minor != 0 {
        format!("SP{service_pack_major}.{service_pack_minor}")
    } else {
        format!("SP{service_pack_major}")
    };
    platform_string(&[
        "Windows",
        release,
        &format!("{major}.{minor}.{build}"),
        &csd,
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_platform_is_spelled_as_the_python_spells_it() {
        assert_eq!(
            platform_string(&["Linux", "6.6.87.2-microsoft-standard-WSL2", "x86_64"]),
            "Linux-6.6.87.2-microsoft-standard-WSL2-x86_64"
        );
        assert_eq!(
            platform_string(&["Linux", "4.18.0-553.186.1.el8_10.x86_64", "x86_64", ""]),
            "Linux-4.18.0-553.186.1.el8_10.x86_64-x86_64"
        );
        assert_eq!(
            platform_string(&["A b", "x/y", "unknown", "c:d"]),
            "A_b-x-y-c-d"
        );
        assert_eq!(
            windows_platform((10, 0, 26200), true, 0, 0),
            "Windows-11-10.0.26200-SP0"
        );
        assert_eq!(
            windows_platform((10, 0, 19045), true, 0, 0),
            "Windows-10-10.0.19045-SP0"
        );
        assert_eq!(
            windows_platform((10, 0, 20348), false, 1, 2),
            "Windows-2022Server-10.0.20348-SP1.2"
        );
    }

    /// The owner's decision H2, as amended: only the Python's libc suffix, only between a
    /// legacy string and a native one.
    #[test]
    fn only_the_pythons_libc_suffix_is_set_aside_and_only_against_a_native_string() {
        let native = "Linux-6.6.87.2-microsoft-standard-WSL2-x86_64";
        let legacy = "Linux-6.6.87.2-microsoft-standard-WSL2-x86_64-with-glibc2.34";
        assert_eq!(same_platform(native, native), Some(SamePlatform::Exactly));
        assert_eq!(
            same_platform(legacy, native),
            Some(SamePlatform::BesideTheLibcSuffix)
        );
        assert_eq!(
            same_platform(native, legacy),
            Some(SamePlatform::BesideTheLibcSuffix)
        );
        // Two legacy strings: the Python's own difference, not set aside.
        assert_eq!(
            same_platform(
                legacy,
                "Linux-6.6.87.2-microsoft-standard-WSL2-x86_64-with-glibc2.42"
            ),
            None
        );
        // A real difference stays one.
        for other in [
            "Linux-6.6.87.3-microsoft-standard-WSL2-x86_64-with-glibc2.34",
            "Linux-6.6.87.2-microsoft-standard-WSL2-aarch64-with-glibc2.34",
            "Linux-6.6.87.2-microsoft-standard-WSL2-x86_64-with-musl1.2",
            "Linux-6.6.87.2-microsoft-standard-WSL2-x86_64-with-glibc",
            "Linux-6.6.87.2-microsoft-standard-WSL2-x86_64-with-glibc2.34-x",
            "Linux-6.6.87.2-microsoft-standard-WSL2-x86_64-extra-with-glibc2.34",
        ] {
            assert_eq!(same_platform(other, native), None, "{other}");
        }
    }

    #[test]
    fn this_hosts_name_and_platform_are_text() {
        let host = host().unwrap();
        assert!(!host.is_empty());
        let platform = platform().unwrap();
        assert!(!platform.contains("-with-"), "{platform}");
    }
}
