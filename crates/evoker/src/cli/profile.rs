//! `evoker profile`: safe, shareable visual profiles / saved themes ("rices").
//!
//! Supports `list`, `save`, `apply`, `export` (`.toml` or `.evoker-rice.tar.gz` with optional
//! wallpaper), `import` (hardened archive extraction with size cap, `--no-same-owner`,
//! `--no-same-permissions`, and symlink/path-traversal blocking), and `delete`.

use std::fs::{self, Permissions};
use std::io::Write;
use std::os::unix::fs::PermissionsExt as _;
use std::path::{Component, Path, PathBuf};
use std::process::{self, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use evoker_core::config::{
    Config, EvokerPaths, MAX_PROFILE_TOML_BYTES, ProfileMeta, RiceProfile, apply_profile_and_save,
    delete_profile, expand_tilde, list_profile_slugs, load_profile, save_profile_atomic,
    validate_profile_slug,
};
use evoker_core::ipc::IpcRequest;

use crate::ipc_client;
use crate::sources::effects::sync_niri_effects;

use super::CliEnv;

/// Maximum accepted `.tar.gz` rice bundle size (`32 MiB`).
pub const MAX_RICE_ARCHIVE_BYTES: u64 = 32 * 1024 * 1024;
/// Maximum bundled wallpaper size (`24 MiB`).
const MAX_BUNDLED_WALLPAPER_BYTES: u64 = 24 * 1024 * 1024;

pub const PROFILE_HELP: &str = "\
Evoker Shell visual profiles / saved themes (safe, shareable rices)

USAGE:
    evoker profile <SUBCOMMAND>

SUBCOMMANDS:
    list
    save <name> [--author <str>] [--desc <str>]
    apply <name>
    export <name> <dest.toml|dest.evoker-rice.tar.gz> [--with-wallpaper]
    import <src.toml|src.evoker-rice.tar.gz> [--name <slug>] [--apply]
    delete <name>

OPTIONS:
    -h, --help  Show this help message
";

/// Parsed subcommand for `evoker profile`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProfileArgs {
    List,
    Save {
        name: String,
        author: String,
        description: String,
    },
    Apply {
        name: String,
    },
    Export {
        name: String,
        dest: PathBuf,
        with_wallpaper: bool,
    },
    Import {
        src: PathBuf,
        name: Option<String>,
        apply: bool,
    },
    Delete {
        name: String,
    },
}

struct TempDirGuard(PathBuf);

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Parses `evoker profile <subcommand ...>` arguments.
pub fn parse_profile_args(args: &[&str]) -> Result<ProfileArgs, String> {
    match args {
        ["list"] => Ok(ProfileArgs::List),
        ["save", name, rest @ ..] => {
            validate_profile_slug(name).map_err(|e| e.to_string())?;
            let mut author = String::new();
            let mut description = String::new();
            let mut idx = 0;
            while idx < rest.len() {
                match rest[idx] {
                    "--author" => {
                        let val = rest
                            .get(idx + 1)
                            .ok_or_else(|| "`--author` requires a value".to_owned())?;
                        author = (*val).to_owned();
                        idx += 2;
                    }
                    "--desc" | "--description" => {
                        let val = rest
                            .get(idx + 1)
                            .ok_or_else(|| "`--desc` requires a value".to_owned())?;
                        description = (*val).to_owned();
                        idx += 2;
                    }
                    other => {
                        return Err(format!("unknown option for `evoker profile save`: {other}"));
                    }
                }
            }
            Ok(ProfileArgs::Save {
                name: (*name).to_owned(),
                author,
                description,
            })
        }
        ["apply", name] => {
            validate_profile_slug(name).map_err(|e| e.to_string())?;
            Ok(ProfileArgs::Apply {
                name: (*name).to_owned(),
            })
        }
        ["export", name, dest, rest @ ..] => {
            validate_profile_slug(name).map_err(|e| e.to_string())?;
            let mut with_wallpaper = false;
            for &flag in rest {
                match flag {
                    "--with-wallpaper" => with_wallpaper = true,
                    other => {
                        return Err(format!(
                            "unknown option for `evoker profile export`: {other}"
                        ));
                    }
                }
            }
            Ok(ProfileArgs::Export {
                name: (*name).to_owned(),
                dest: PathBuf::from(dest),
                with_wallpaper,
            })
        }
        ["import", src, rest @ ..] => {
            let mut name: Option<String> = None;
            let mut apply = false;
            let mut idx = 0;
            while idx < rest.len() {
                match rest[idx] {
                    "--name" => {
                        let val = rest
                            .get(idx + 1)
                            .ok_or_else(|| "`--name` requires a slug".to_owned())?;
                        validate_profile_slug(val).map_err(|e| e.to_string())?;
                        name = Some((*val).to_owned());
                        idx += 2;
                    }
                    "--apply" => {
                        apply = true;
                        idx += 1;
                    }
                    other => {
                        return Err(format!(
                            "unknown option for `evoker profile import`: {other}"
                        ));
                    }
                }
            }
            Ok(ProfileArgs::Import {
                src: PathBuf::from(src),
                name,
                apply,
            })
        }
        ["delete", name] => {
            validate_profile_slug(name).map_err(|e| e.to_string())?;
            Ok(ProfileArgs::Delete {
                name: (*name).to_owned(),
            })
        }
        _ => Err("invalid `evoker profile` arguments (try `evoker profile --help`)".to_owned()),
    }
}

/// Executes `evoker profile ...` against the current XDG environment.
pub fn run_profile(args: ProfileArgs, stdout: &mut dyn Write, stderr: &mut dyn Write) -> u8 {
    let env = CliEnv::capture();
    let Some(paths) = env.resolve_paths() else {
        let _ = writeln!(stderr, "evoker profile: unable to resolve XDG paths");
        return 1;
    };
    match execute_profile(
        args,
        &paths,
        env.home.as_deref(),
        env.runtime_dir.as_deref(),
        stdout,
    ) {
        Ok(()) => 0,
        Err(err) => {
            let _ = writeln!(stderr, "evoker profile: {err}");
            1
        }
    }
}

fn load_current_config(paths: &EvokerPaths) -> Result<Config, String> {
    let cfg_path = paths.config_file();
    if cfg_path.is_file() {
        Config::from_file(&cfg_path).map_err(|e| e.to_string())
    } else {
        Ok(Config::default())
    }
}

fn execute_profile(
    args: ProfileArgs,
    paths: &EvokerPaths,
    home: Option<&Path>,
    runtime_dir: Option<&Path>,
    stdout: &mut dyn Write,
) -> Result<(), String> {
    let profiles_dir = paths.profiles_dir();
    match args {
        ProfileArgs::List => {
            let slugs = list_profile_slugs(&profiles_dir);
            if slugs.is_empty() {
                let _ = writeln!(stdout, "(no saved profiles in {})", profiles_dir.display());
            } else {
                for slug in slugs {
                    let desc = load_profile(&profiles_dir, &slug)
                        .ok()
                        .map(|p| p.meta.description)
                        .unwrap_or_default();
                    if desc.is_empty() {
                        let _ = writeln!(stdout, "{slug}");
                    } else {
                        let _ = writeln!(stdout, "{slug}\t{desc}");
                    }
                }
            }
            Ok(())
        }
        ProfileArgs::Save {
            name,
            author,
            description,
        } => {
            let cfg = load_current_config(paths)?;
            let profile = RiceProfile::from_config(
                &cfg,
                ProfileMeta {
                    name: name.clone(),
                    author,
                    description,
                    evoker_version: env!("CARGO_PKG_VERSION").to_owned(),
                },
                Some(cfg.palette.fixed),
            );
            let saved =
                save_profile_atomic(&profiles_dir, &name, &profile).map_err(|e| e.to_string())?;
            let _ = writeln!(stdout, "saved profile `{name}` -> {}", saved.display());
            Ok(())
        }
        ProfileArgs::Apply { name } => apply_named_profile(&name, paths, runtime_dir, stdout),
        ProfileArgs::Export {
            name,
            dest,
            with_wallpaper,
        } => {
            let profile = load_profile(&profiles_dir, &name).map_err(|e| e.to_string())?;
            let wallpaper = if with_wallpaper {
                let cfg = load_current_config(paths)?;
                resolve_exportable_wallpaper(&cfg.wallpaper.current, home)
            } else {
                None
            };
            export_profile_to(&profile, &dest, wallpaper.as_deref())?;
            let _ = writeln!(stdout, "exported profile `{name}` -> {}", dest.display());
            Ok(())
        }
        ProfileArgs::Import { src, name, apply } => {
            let (slug, installed_path) = import_profile_from(
                &src,
                name.as_deref(),
                &profiles_dir,
                &paths.data_dir.join("profile-wallpapers"),
            )?;
            let _ = writeln!(
                stdout,
                "imported profile `{slug}` -> {}",
                installed_path.display()
            );
            if apply {
                apply_named_profile(&slug, paths, runtime_dir, stdout)?;
            }
            Ok(())
        }
        ProfileArgs::Delete { name } => {
            delete_profile(&profiles_dir, &name).map_err(|e| e.to_string())?;
            let _ = writeln!(stdout, "deleted profile `{name}`");
            Ok(())
        }
    }
}

fn apply_named_profile(
    name: &str,
    paths: &EvokerPaths,
    runtime_dir: Option<&Path>,
    stdout: &mut dyn Write,
) -> Result<(), String> {
    let profile = load_profile(&paths.profiles_dir(), name).map_err(|e| e.to_string())?;
    let current = load_current_config(paths)?;
    let (merged, backup) = apply_profile_and_save(
        &paths.config_file(),
        &paths.backups_dir(),
        &current,
        &profile,
    )
    .map_err(|e| e.to_string())?;
    let _ = sync_niri_effects(&merged.effects, paths);
    if let Some(bak) = backup {
        let _ = writeln!(stdout, "backup: {}", bak.display());
    }
    let _ = writeln!(stdout, "applied profile `{name}`");
    // Live-reload running daemon if its IPC socket is reachable; non-fatal if daemon is stopped.
    if paths.ipc_socket().is_some_and(|s| s.exists()) {
        let mut sink_out = Vec::new();
        let mut sink_err = Vec::new();
        let code = ipc_client::run_ctl(
            &IpcRequest::Reload,
            runtime_dir,
            &mut sink_out,
            &mut sink_err,
        );
        if code == 0 {
            let _ = writeln!(stdout, "reloaded running evoker daemon");
        }
    }
    Ok(())
}

fn is_allowed_wallpaper_ext(ext: &str) -> bool {
    ["png", "jpg", "jpeg", "webp"]
        .iter()
        .any(|v| ext.eq_ignore_ascii_case(v))
}

pub(crate) fn resolve_exportable_wallpaper(raw: &str, home: Option<&Path>) -> Option<PathBuf> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let path = expand_tilde(trimmed, home).ok()?;
    let meta = fs::metadata(&path).ok()?;
    if !meta.is_file() || meta.len() == 0 || meta.len() > MAX_BUNDLED_WALLPAPER_BYTES {
        return None;
    }
    let ext = path.extension()?.to_str()?;
    is_allowed_wallpaper_ext(ext).then_some(path)
}

fn is_tar_gz_path(path: &Path) -> bool {
    let lower = path.to_string_lossy().to_ascii_lowercase();
    lower.ends_with(".tar.gz") || lower.ends_with(".tgz")
}

fn create_private_temp_dir(prefix: &str) -> Result<TempDirGuard, String> {
    static SEQ: AtomicU64 = AtomicU64::new(0);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let seq = SEQ.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("{prefix}-{}-{nanos}-{seq}", process::id()));
    fs::create_dir_all(&dir).map_err(|e| format!("failed to create temp dir: {e}"))?;
    let _ = fs::set_permissions(&dir, Permissions::from_mode(0o700));
    Ok(TempDirGuard(dir))
}

/// Exports `profile` to `.toml` or `.evoker-rice.tar.gz` (never bundling raw `config.toml`).
pub fn export_profile_to(
    profile: &RiceProfile,
    dest: &Path,
    wallpaper: Option<&Path>,
) -> Result<(), String> {
    let serialized = profile.to_toml_string().map_err(|e| e.to_string())?;
    if !is_tar_gz_path(dest) {
        if let Some(parent) = dest.parent()
            && !parent.as_os_str().is_empty()
        {
            fs::create_dir_all(parent).map_err(|e| format!("failed to create dest dir: {e}"))?;
        }
        fs::write(dest, serialized)
            .map_err(|e| format!("failed to write `{}`: {e}", dest.display()))?;
        return Ok(());
    }

    let stage = create_private_temp_dir("evoker-rice-export")?;
    fs::write(stage.0.join("profile.toml"), serialized)
        .map_err(|e| format!("failed to stage profile.toml: {e}"))?;
    if let Some(wp) = wallpaper
        && let Some(ext) = wp.extension().and_then(|e| e.to_str())
        && is_allowed_wallpaper_ext(ext)
    {
        let ext_lower = ext.to_ascii_lowercase();
        let _ = fs::copy(wp, stage.0.join(format!("wallpaper.{ext_lower}")));
    }

    if let Some(parent) = dest.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent).map_err(|e| format!("failed to create dest dir: {e}"))?;
    }
    let status = Command::new("tar")
        .arg("-czf")
        .arg(dest)
        .arg("-C")
        .arg(&stage.0)
        .arg(".")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .status()
        .map_err(|e| format!("failed to execute `tar`: {e}"))?;
    if !status.success() {
        return Err(format!("`tar` failed creating `{}`", dest.display()));
    }
    Ok(())
}

/// Validates raw archive member paths listed by `tar -tzf` before extracting anything.
fn validate_tar_member_list(listing: &str) -> Result<(), String> {
    for raw in listing.lines() {
        let entry = raw.trim();
        if entry.is_empty() || entry == "." || entry == "./" {
            continue;
        }
        if entry.starts_with('/') || entry.contains('\\') || entry.contains('\0') {
            return Err(format!("unsafe archive member path rejected: `{entry}`"));
        }
        for comp in Path::new(entry).components() {
            match comp {
                Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                    return Err(format!("path traversal rejected in archive: `{entry}`"));
                }
                Component::CurDir | Component::Normal(_) => {}
            }
        }
    }
    Ok(())
}

/// Recursively audits every extracted filesystem entry to reject symlinks, special files,
/// and paths escaping `root_canon`.
fn audit_extracted_tree(root_canon: &Path, dir: &Path, depth: usize) -> Result<(), String> {
    if depth > 4 {
        return Err("archive directory nesting exceeds safe depth".to_owned());
    }
    let entries = fs::read_dir(dir).map_err(|e| format!("failed to read extracted dir: {e}"))?;
    for entry in entries {
        let entry = entry.map_err(|e| format!("failed to inspect extracted entry: {e}"))?;
        let path = entry.path();
        let meta = fs::symlink_metadata(&path)
            .map_err(|e| format!("failed to stat extracted entry: {e}"))?;
        let ft = meta.file_type();
        if ft.is_symlink() {
            return Err(format!(
                "symlink rejected in rice archive: `{}`",
                path.display()
            ));
        }
        let canon = fs::canonicalize(&path)
            .map_err(|e| format!("failed to canonicalize extracted entry: {e}"))?;
        if !canon.starts_with(root_canon) {
            return Err(format!(
                "extracted path escapes sandbox root: `{}`",
                path.display()
            ));
        }
        if ft.is_dir() {
            audit_extracted_tree(root_canon, &path, depth + 1)?;
        } else if !ft.is_file() {
            return Err(format!(
                "non-regular file rejected in rice archive: `{}`",
                path.display()
            ));
        }
    }
    Ok(())
}

/// Imports a `.toml` or `.evoker-rice.tar.gz` profile safely into `profiles_dir` (`0600`).
pub fn import_profile_from(
    src: &Path,
    override_slug: Option<&str>,
    profiles_dir: &Path,
    wallpapers_dir: &Path,
) -> Result<(String, PathBuf), String> {
    let src_meta =
        fs::symlink_metadata(src).map_err(|e| format!("cannot access `{}`: {e}", src.display()))?;
    if !src_meta.file_type().is_file() {
        return Err(format!("`{}` is not a regular file", src.display()));
    }

    if !is_tar_gz_path(src) {
        if src_meta.len() > MAX_PROFILE_TOML_BYTES as u64 {
            return Err(format!(
                "profile `{}` exceeds {MAX_PROFILE_TOML_BYTES} bytes",
                src.display()
            ));
        }
        let raw = fs::read_to_string(src)
            .map_err(|e| format!("failed to read `{}`: {e}", src.display()))?;
        let profile = RiceProfile::from_toml_str(&raw).map_err(|e| e.to_string())?;
        let slug = match override_slug {
            Some(s) => validate_profile_slug(s)
                .map_err(|e| e.to_string())?
                .to_owned(),
            None => validate_profile_slug(&profile.meta.name)
                .map_err(|e| e.to_string())?
                .to_owned(),
        };
        let installed =
            save_profile_atomic(profiles_dir, &slug, &profile).map_err(|e| e.to_string())?;
        return Ok((slug, installed));
    }

    if src_meta.len() > MAX_RICE_ARCHIVE_BYTES {
        return Err(format!(
            "archive `{}` exceeds {MAX_RICE_ARCHIVE_BYTES} bytes",
            src.display()
        ));
    }

    // 1. Pre-flight member list inspection before touching disk.
    let list_out = Command::new("tar")
        .arg("-tzf")
        .arg(src)
        .stdin(Stdio::null())
        .stderr(Stdio::piped())
        .output()
        .map_err(|e| format!("failed to run `tar -tzf`: {e}"))?;
    if !list_out.status.success() {
        return Err("invalid or corrupted `.tar.gz` rice archive".to_owned());
    }
    let listing = String::from_utf8_lossy(&list_out.stdout);
    validate_tar_member_list(&listing)?;

    // 2. Hardened extraction (`--no-same-owner --no-same-permissions`) into private temp dir.
    let extract = create_private_temp_dir("evoker-rice-import")?;
    let status = Command::new("tar")
        .args(["--no-same-owner", "--no-same-permissions", "-xzf"])
        .arg(src)
        .arg("-C")
        .arg(&extract.0)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .status()
        .map_err(|e| format!("failed to extract archive with `tar`: {e}"))?;
    if !status.success() {
        return Err("`tar` failed extracting rice archive".to_owned());
    }

    // 3. Reject symlinks, special files, and root escapes across the extracted tree.
    let root_canon = fs::canonicalize(&extract.0)
        .map_err(|e| format!("failed to canonicalize extract dir: {e}"))?;
    audit_extracted_tree(&root_canon, &extract.0, 0)?;

    // 4. Validate `profile.toml` strictly before installing anything into `profiles_dir`.
    let profile_path = extract.0.join("profile.toml");
    let pmeta = fs::symlink_metadata(&profile_path)
        .map_err(|_| "rice archive is missing `profile.toml`".to_owned())?;
    if !pmeta.file_type().is_file() || pmeta.len() > MAX_PROFILE_TOML_BYTES as u64 {
        return Err("`profile.toml` in archive is invalid or too large".to_owned());
    }
    let raw = fs::read_to_string(&profile_path)
        .map_err(|e| format!("failed to read `profile.toml` from archive: {e}"))?;
    let profile = RiceProfile::from_toml_str(&raw).map_err(|e| e.to_string())?;
    let slug = match override_slug {
        Some(s) => validate_profile_slug(s)
            .map_err(|e| e.to_string())?
            .to_owned(),
        None => validate_profile_slug(&profile.meta.name)
            .map_err(|e| e.to_string())?
            .to_owned(),
    };
    let installed =
        save_profile_atomic(profiles_dir, &slug, &profile).map_err(|e| e.to_string())?;

    // 5. Optional bundled wallpaper (`wallpaper.<ext>`), strictly regular + size-capped.
    for ext in ["png", "jpg", "jpeg", "webp"] {
        let wp = extract.0.join(format!("wallpaper.{ext}"));
        if let Ok(m) = fs::symlink_metadata(&wp)
            && m.file_type().is_file()
            && m.len() > 0
            && m.len() <= MAX_BUNDLED_WALLPAPER_BYTES
        {
            let _ = fs::create_dir_all(wallpapers_dir);
            let _ = fs::copy(&wp, wallpapers_dir.join(format!("{slug}.{ext}")));
            break;
        }
    }

    Ok((slug, installed))
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::{MetadataExt as _, symlink};

    use super::*;

    #[test]
    fn parses_all_profile_cli_subcommands_and_rejects_bad_slugs() {
        assert_eq!(parse_profile_args(&["list"]), Ok(ProfileArgs::List));
        assert_eq!(
            parse_profile_args(&[
                "save",
                "cyber-01",
                "--author",
                "jeffer",
                "--desc",
                "Neon rice"
            ]),
            Ok(ProfileArgs::Save {
                name: "cyber-01".into(),
                author: "jeffer".into(),
                description: "Neon rice".into(),
            })
        );
        assert_eq!(
            parse_profile_args(&["apply", "cyber-01"]),
            Ok(ProfileArgs::Apply {
                name: "cyber-01".into(),
            })
        );
        assert_eq!(
            parse_profile_args(&[
                "export",
                "cyber-01",
                "/tmp/a.evoker-rice.tar.gz",
                "--with-wallpaper"
            ]),
            Ok(ProfileArgs::Export {
                name: "cyber-01".into(),
                dest: PathBuf::from("/tmp/a.evoker-rice.tar.gz"),
                with_wallpaper: true,
            })
        );
        assert_eq!(
            parse_profile_args(&["import", "/tmp/a.toml", "--name", "ok_name", "--apply"]),
            Ok(ProfileArgs::Import {
                src: PathBuf::from("/tmp/a.toml"),
                name: Some("ok_name".into()),
                apply: true,
            })
        );
        assert_eq!(
            parse_profile_args(&["delete", "cyber-01"]),
            Ok(ProfileArgs::Delete {
                name: "cyber-01".into(),
            })
        );
        assert!(parse_profile_args(&["save", "../evil"]).is_err());
        assert!(parse_profile_args(&["apply", "a/b"]).is_err());
        assert!(parse_profile_args(&["import", "x.toml", "--name", ".."]).is_err());
    }

    #[test]
    fn tar_member_validator_blocks_traversal_and_absolute_paths() {
        assert!(validate_tar_member_list("./\n./profile.toml\nwallpaper.png\n").is_ok());
        assert!(validate_tar_member_list("../etc/passwd\n").is_err());
        assert!(validate_tar_member_list("/etc/passwd\n").is_err());
        assert!(validate_tar_member_list("sub/../../escape\n").is_err());
    }

    #[test]
    fn export_and_import_tarball_roundtrip_blocks_symlinks_and_never_leaks_api_key() {
        let work = create_private_temp_dir("evoker-cli-profile-test").expect("tmp");
        let profiles_dir = work.0.join("profiles");
        let wallpapers_dir = work.0.join("wallpapers");

        let mut cfg = Config::default();
        cfg.ai.api_key = "sk-do-not-export-this".to_owned();
        cfg.effects.bars_opacity = 82;
        cfg.effects.compositor_blur = true;

        let profile = RiceProfile::from_config(
            &cfg,
            ProfileMeta {
                name: "nord-glass".to_owned(),
                author: "tester".to_owned(),
                description: "Glass blur".to_owned(),
                evoker_version: "0.3.0".to_owned(),
            },
            None,
        );
        let bundle = work.0.join("nord-glass.evoker-rice.tar.gz");
        export_profile_to(&profile, &bundle, None).expect("export tar.gz");

        // Verify archive contains profile.toml and zero config.toml.
        let list = Command::new("tar")
            .args(["-tzf"])
            .arg(&bundle)
            .output()
            .expect("tar list");
        let members = String::from_utf8_lossy(&list.stdout);
        assert!(members.contains("profile.toml"));
        assert!(!members.contains("config.toml"));

        let (slug, installed) =
            import_profile_from(&bundle, None, &profiles_dir, &wallpapers_dir).expect("import");
        assert_eq!(slug, "nord-glass");
        assert_eq!(fs::metadata(&installed).unwrap().mode() & 0o777, 0o600);
        let raw_installed = fs::read_to_string(&installed).unwrap();
        assert!(!raw_installed.contains("sk-do-not-export-this"));
        assert!(!raw_installed.contains("api_key"));

        // Malicious tarball containing a symlink must be rejected.
        let evil_stage = work.0.join("evil-stage");
        fs::create_dir_all(&evil_stage).unwrap();
        symlink("/etc/passwd", evil_stage.join("profile.toml")).unwrap();
        let evil_tar = work.0.join("evil.evoker-rice.tar.gz");
        let status = Command::new("tar")
            .arg("-czf")
            .arg(&evil_tar)
            .arg("-C")
            .arg(&evil_stage)
            .arg("profile.toml")
            .status()
            .expect("pack evil tar");
        assert!(status.success());
        let err = import_profile_from(&evil_tar, Some("evil"), &profiles_dir, &wallpapers_dir)
            .expect_err("symlink tar must be rejected");
        assert!(err.contains("symlink"), "unexpected error: {err}");
        assert!(!profiles_dir.join("evil.toml").exists());
    }
}
