//! `evoker update`: checks GitHub Releases, verifies SHA-256 checksums, and atomically replaces the binary.

use std::env;
use std::fs::{self, Permissions};
use std::io::{self, Read as _};
use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};
use std::process::{self, Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::Deserialize;
use ureq::Agent;
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};

use crate::sources::http::{read_bounded_body, validate_https_url};

use super::{CliEnv, UpdateArgs, find_executable};

const RELEASES_LATEST_URL: &str =
    "https://api.github.com/repos/Imperiumjervi/evoker-shell/releases/latest";
const METADATA_TIMEOUT: Duration = Duration::from_secs(10);
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(60);
const MAX_JSON_BYTES: usize = 512 * 1024;
const MAX_CHECKSUM_BYTES: usize = 64 * 1024;
const MAX_ARCHIVE_BYTES: usize = 32 * 1024 * 1024;

/// Parsed semantic version tuple `(major, minor, patch)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct SemVer {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
}

/// Subset of the GitHub Releases API JSON response needed by `evoker update`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct ReleaseInfo {
    pub tag_name: String,
    #[serde(default)]
    pub html_url: String,
    #[serde(default)]
    pub assets: Vec<ReleaseAsset>,
}

/// Single downloadable asset entry in a GitHub Release.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct ReleaseAsset {
    pub name: String,
    pub browser_download_url: String,
}

/// Matched tarball + checksum URLs for a release and CPU architecture.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SelectedAssets<'a> {
    pub archive_name: &'a str,
    pub archive_url: &'a str,
    pub checksums_url: &'a str,
}

struct TempDirGuard(PathBuf);

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Parses `"v0.2.3"` or `"0.2.3"` (ignoring optional `-prerelease`/`+build` suffixes) into [`SemVer`].
#[must_use]
pub fn parse_semver(raw: &str) -> Option<SemVer> {
    let trimmed = raw.trim().strip_prefix('v').unwrap_or(raw.trim());
    let core = trimmed.split(['-', '+']).next()?;
    let mut parts = core.split('.');
    let major = parts.next()?.parse::<u64>().ok()?;
    let minor = parts.next()?.parse::<u64>().ok()?;
    let patch = parts.next()?.parse::<u64>().ok()?;
    if parts.next().is_some() {
        return None;
    }
    Some(SemVer {
        major,
        minor,
        patch,
    })
}

/// Returns `true` when `latest` is strictly greater than `current`.
#[must_use]
pub fn is_newer_version(current: &str, latest: &str) -> Option<bool> {
    Some(parse_semver(latest)? > parse_semver(current)?)
}

/// Parses a GitHub Releases API JSON payload.
pub fn parse_release_json(raw: &[u8]) -> Result<ReleaseInfo, String> {
    serde_json::from_slice::<ReleaseInfo>(raw)
        .map_err(|err| format!("respuesta JSON inválida de GitHub Releases: {err}"))
}

const RELEASE_DOWNLOAD_PREFIX: &str =
    "https://github.com/Imperiumjervi/evoker-shell/releases/download/";

fn is_single_segment_filename(name: &str) -> bool {
    !name.is_empty()
        && !name.contains('/')
        && !name.contains('\\')
        && !name.contains('\0')
        && name != "."
        && name != ".."
        && !name.contains("..")
}

fn is_pinned_release_url(url: &str) -> bool {
    url.starts_with(RELEASE_DOWNLOAD_PREFIX)
        && !url.chars().any(|c| c.is_control() || c.is_whitespace())
}

/// Selects the portable Linux tarball and `SHA256SUMS.txt` asset for `arch` (e.g. `x86_64`).
#[must_use]
pub fn select_release_assets<'a>(
    release: &'a ReleaseInfo,
    arch: &str,
) -> Option<SelectedAssets<'a>> {
    let expected_archive = format!("evoker-{}-linux-{arch}.tar.gz", release.tag_name);
    let archive = release
        .assets
        .iter()
        .find(|a| a.name == expected_archive && is_single_segment_filename(&a.name))
        .or_else(|| {
            let suffix = format!("-linux-{arch}.tar.gz");
            release.assets.iter().find(|a| {
                a.name.starts_with("evoker-")
                    && a.name.ends_with(&suffix)
                    && is_single_segment_filename(&a.name)
            })
        })?;
    let checksums = release.assets.iter().find(|a| a.name == "SHA256SUMS.txt")?;
    if !is_pinned_release_url(&archive.browser_download_url)
        || !is_pinned_release_url(&checksums.browser_download_url)
    {
        return None;
    }
    Some(SelectedAssets {
        archive_name: &archive.name,
        archive_url: &archive.browser_download_url,
        checksums_url: &checksums.browser_download_url,
    })
}

/// Extracts the expected lowercase SHA-256 hex digest for `filename` from `SHA256SUMS.txt`.
#[must_use]
pub fn parse_sha256_for_file(checksums_text: &str, filename: &str) -> Option<String> {
    for line in checksums_text.lines() {
        let mut parts = line.split_whitespace();
        let Some(hash) = parts.next() else {
            continue;
        };
        let Some(name_raw) = parts.next() else {
            continue;
        };
        let name = name_raw.trim_start_matches('*');
        if name == filename && is_valid_sha256_hex(hash) {
            return Some(hash.to_ascii_lowercase());
        }
    }
    None
}

fn is_valid_sha256_hex(raw: &str) -> bool {
    raw.len() == 64 && raw.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Executes `evoker update`, writing progress to `stdout` and errors to `stderr`.
pub fn run_update(args: UpdateArgs, stdout: &mut dyn io::Write, stderr: &mut dyn io::Write) -> u8 {
    let current = env!("CARGO_PKG_VERSION");
    let _ = writeln!(
        stdout,
        "evoker: versión instalada v{current}; consultando última release..."
    );

    let release_bytes = match https_get_bytes(RELEASES_LATEST_URL, METADATA_TIMEOUT, MAX_JSON_BYTES)
    {
        Ok(bytes) => bytes,
        Err(err) => {
            let _ = writeln!(
                stderr,
                "evoker: no se pudo consultar GitHub Releases: {err}"
            );
            return 1;
        }
    };
    let release = match parse_release_json(&release_bytes) {
        Ok(info) => info,
        Err(err) => {
            let _ = writeln!(stderr, "evoker: {err}");
            return 1;
        }
    };

    match is_newer_version(current, &release.tag_name) {
        Some(false) => {
            let _ = writeln!(
                stdout,
                "evoker: ya estás en la última versión (v{current}, release {}).",
                release.tag_name
            );
            return 0;
        }
        Some(true) => {
            let url_note = if release.html_url.is_empty() {
                String::new()
            } else {
                format!(" ({})", release.html_url)
            };
            let _ = writeln!(
                stdout,
                "evoker: nueva versión disponible: v{current} -> {}{url_note}",
                release.tag_name
            );
        }
        None => {
            let _ = writeln!(
                stderr,
                "evoker: no se pudo comparar la versión local v{current} con `{}`.",
                release.tag_name
            );
            return 1;
        }
    }

    if args.check_only {
        return 0;
    }

    let arch = env::consts::ARCH;
    let Some(assets) = select_release_assets(&release, arch) else {
        let _ = writeln!(
            stderr,
            "evoker: la release {} no incluye binario portable + SHA256SUMS.txt para linux-{arch}.",
            release.tag_name
        );
        return 1;
    };

    let env_snap = CliEnv::capture();
    let target_bin = match resolve_install_target(env_snap.home.as_deref()) {
        Ok(path) => path,
        Err(msg) => {
            let _ = writeln!(stderr, "evoker: {msg}");
            return 1;
        }
    };

    if let Err(msg) = check_target_writable(&target_bin) {
        let _ = writeln!(stderr, "evoker: {msg}");
        return 1;
    }

    if !args.assume_yes {
        if !stdin_is_tty() {
            let _ = writeln!(
                stderr,
                "evoker: stdin no es una TTY; pasa `--yes` para confirmar la actualización en scripts."
            );
            return 1;
        }
        let _ = write!(
            stdout,
            "¿Actualizar `{}` a {}? [s/N]: ",
            target_bin.display(),
            release.tag_name
        );
        let _ = stdout.flush();
        let mut reply = String::new();
        if io::stdin().read_line(&mut reply).is_err() || !is_affirmative(&reply) {
            let _ = writeln!(stdout, "evoker: actualización cancelada.");
            return 0;
        }
    }

    let walls_updated = match download_verify_and_install(&env_snap, &assets, &target_bin, stdout) {
        Ok(updated) => updated,
        Err(msg) => {
            let _ = writeln!(stderr, "evoker: {msg}");
            return 1;
        }
    };

    if walls_updated {
        let _ = writeln!(
            stdout,
            "evoker: actualizados `evoker` y `evoker-walls` correctamente a {} en `{}`.\n\
             Ejecuta `evoker restart` para aplicar la nueva versión.",
            release.tag_name,
            target_bin.display()
        );
    } else {
        let _ = writeln!(
            stdout,
            "evoker: actualizado correctamente a {} en `{}`.\n\
             Ejecuta `evoker restart` para aplicar la nueva versión.",
            release.tag_name,
            target_bin.display()
        );
    }
    0
}

fn download_verify_and_install(
    env_snap: &CliEnv,
    assets: &SelectedAssets<'_>,
    target_bin: &Path,
    stdout: &mut dyn io::Write,
) -> Result<bool, String> {
    let sha_bin = find_executable("sha256sum", env_snap.home.as_deref()).ok_or_else(|| {
        "no se encontró `sha256sum` en PATH; se aborta para no instalar binarios sin verificar"
            .to_owned()
    })?;
    let tar_bin = find_executable("tar", env_snap.home.as_deref())
        .ok_or_else(|| "no se encontró `tar` en PATH para extraer el archivo".to_owned())?;

    let temp_dir = create_update_temp_dir(env_snap)?;
    let _guard = TempDirGuard(temp_dir.clone());

    let _ = writeln!(stdout, "evoker: descargando SHA256SUMS.txt...");
    let sums_bytes = https_get_bytes(assets.checksums_url, METADATA_TIMEOUT, MAX_CHECKSUM_BYTES)?;
    let sums_text = std::str::from_utf8(&sums_bytes)
        .map_err(|_| "SHA256SUMS.txt no es UTF-8 válido".to_owned())?;
    let expected_sha = parse_sha256_for_file(sums_text, assets.archive_name).ok_or_else(|| {
        format!(
            "SHA256SUMS.txt no contiene una suma válida para `{}`",
            assets.archive_name
        )
    })?;

    let _ = writeln!(stdout, "evoker: descargando {}...", assets.archive_name);
    let archive_bytes = https_get_bytes(assets.archive_url, DOWNLOAD_TIMEOUT, MAX_ARCHIVE_BYTES)?;
    let archive_path = temp_dir.join(assets.archive_name);
    fs::write(&archive_path, &archive_bytes)
        .map_err(|err| format!("no se pudo guardar el archivo temporal: {err}"))?;

    let actual_sha = compute_sha256(&sha_bin, &archive_path)?;
    if actual_sha != expected_sha {
        return Err(format!(
            "verificación SHA-256 fallida para `{}` (esperado {expected_sha}, obtenido {actual_sha})",
            assets.archive_name
        ));
    }
    let _ = writeln!(stdout, "evoker: SHA-256 verificado correctamente.");

    let extract_dir = temp_dir.join("extract");
    fs::create_dir_all(&extract_dir)
        .map_err(|err| format!("no se pudo crear directorio de extracción: {err}"))?;
    let tar_status = Command::new(&tar_bin)
        .args(["--no-same-owner", "--no-same-permissions", "-xzf"])
        .arg(&archive_path)
        .arg("-C")
        .arg(&extract_dir)
        .status()
        .map_err(|err| format!("no se pudo ejecutar `tar`: {err}"))?;
    if !tar_status.success() {
        return Err("`tar` falló al extraer el paquete de actualización".to_owned());
    }

    let extracted_bin = find_extracted_evoker_binary(&extract_dir)?;
    fs::set_permissions(&extracted_bin, Permissions::from_mode(0o755))
        .map_err(|err| format!("no se pudieron aplicar permisos 0755: {err}"))?;

    let verify_status = Command::new(&extracted_bin)
        .arg("--version")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_err(|err| format!("no se pudo validar el binario descargado: {err}"))?;
    if !verify_status.success() {
        return Err("el binario descargado falló la comprobación `--version`".to_owned());
    }

    atomic_install_binary(&extracted_bin, target_bin)?;

    let walls_target = resolve_walls_install_target(env_snap.home.as_deref(), target_bin);
    let walls_updated = match walls_target {
        Some(path) => maybe_update_installed_walls(&extract_dir, &path)?,
        None => false,
    };
    Ok(walls_updated)
}

fn create_update_temp_dir(env_snap: &CliEnv) -> Result<PathBuf, String> {
    let base = env_snap
        .resolve_paths()
        .map(|p| p.cache_dir)
        .unwrap_or_else(env::temp_dir);
    fs::create_dir_all(&base).map_err(|err| {
        format!(
            "no se pudo crear directorio base `{}`: {err}",
            base.display()
        )
    })?;
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let dir = base.join(format!("update-{}-{nanos}", process::id()));
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt as _;
        builder.mode(0o700);
    }
    builder.create(&dir).map_err(|err| {
        format!(
            "no se pudo crear directorio temporal `{}`: {err}",
            dir.display()
        )
    })?;
    Ok(dir)
}

fn compute_sha256(sha_bin: &Path, file_path: &Path) -> Result<String, String> {
    let output = Command::new(sha_bin)
        .arg(file_path)
        .output()
        .map_err(|err| format!("no se pudo ejecutar `sha256sum`: {err}"))?;
    if !output.status.success() {
        return Err("`sha256sum` devolvió error al calcular el hash".to_owned());
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    let hash = stdout
        .split_whitespace()
        .next()
        .map(str::to_ascii_lowercase)
        .filter(|h| is_valid_sha256_hex(h))
        .ok_or_else(|| "salida inesperada de `sha256sum`".to_owned())?;
    Ok(hash)
}

fn is_safe_extracted_regular_file(root_canon: &Path, candidate: &Path) -> bool {
    let Ok(meta) = fs::symlink_metadata(candidate) else {
        return false;
    };
    if !meta.file_type().is_file() {
        return false;
    }
    fs::canonicalize(candidate).is_ok_and(|canon| canon.starts_with(root_canon))
}

fn find_extracted_binary(root: &Path, binary_name: &str) -> Result<PathBuf, String> {
    let root_canon = fs::canonicalize(root)
        .map_err(|err| format!("no se pudo canonicalizar directorio de extracción: {err}"))?;
    let direct = root.join(binary_name);
    if is_safe_extracted_regular_file(&root_canon, &direct) {
        return Ok(direct);
    }
    if let Ok(entries) = fs::read_dir(root) {
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(meta) = fs::symlink_metadata(&path) else {
                continue;
            };
            if meta.file_type().is_dir() {
                let nested = path.join(binary_name);
                if is_safe_extracted_regular_file(&root_canon, &nested) {
                    return Ok(nested);
                }
            }
        }
    }
    Err(format!(
        "el archivo descargado no contiene un binario regular `{binary_name}` dentro del paquete"
    ))
}

fn find_extracted_evoker_binary(root: &Path) -> Result<PathBuf, String> {
    find_extracted_binary(root, "evoker")
}

fn resolve_walls_install_target(home: Option<&Path>, evoker_target: &Path) -> Option<PathBuf> {
    home.map(|h| h.join(".local").join("bin").join("evoker-walls"))
        .or_else(|| evoker_target.parent().map(|p| p.join("evoker-walls")))
}

/// Updates `evoker-walls` atomically (`0755`) ONLY if already installed at `walls_target`
/// and present as a valid regular binary inside `extract_dir`.
fn maybe_update_installed_walls(extract_dir: &Path, walls_target: &Path) -> Result<bool, String> {
    if !walls_target.is_file() {
        return Ok(false);
    }
    let Ok(extracted_walls) = find_extracted_binary(extract_dir, "evoker-walls") else {
        return Ok(false);
    };
    fs::set_permissions(&extracted_walls, Permissions::from_mode(0o755))
        .map_err(|err| format!("no se pudieron aplicar permisos 0755 a evoker-walls: {err}"))?;
    let verify_status = Command::new(&extracted_walls)
        .arg("--version")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_err(|err| format!("no se pudo validar `evoker-walls` descargado: {err}"))?;
    if !verify_status.success() {
        return Err("el binario `evoker-walls` descargado falló `--version`".to_owned());
    }
    atomic_install_binary(&extracted_walls, walls_target)?;
    Ok(true)
}

fn resolve_install_target(home: Option<&Path>) -> Result<PathBuf, String> {
    if let Ok(exe) = env::current_exe() {
        return Ok(exe);
    }
    home.map(|h| h.join(".local").join("bin").join("evoker"))
        .ok_or_else(|| "no se pudo resolver la ruta del binario `evoker`".to_owned())
}

fn check_target_writable(target: &Path) -> Result<(), String> {
    let parent = target
        .parent()
        .ok_or_else(|| format!("ruta de destino inválida: `{}`", target.display()))?;
    let probe = parent.join(format!(".evoker-write-probe-{}", process::id()));
    match fs::File::create(&probe) {
        Ok(_) => {
            let _ = fs::remove_file(&probe);
            Ok(())
        }
        Err(err) => Err(format!(
            "sin permiso de escritura en `{}` ({err}). Si Evoker fue instalado por gestor de paquetes, actualiza desde ahí.",
            parent.display()
        )),
    }
}

fn atomic_install_binary(src: &Path, dst: &Path) -> Result<(), String> {
    let parent = dst
        .parent()
        .ok_or_else(|| format!("ruta de destino inválida: `{}`", dst.display()))?;
    let name = dst.file_name().and_then(|n| n.to_str()).unwrap_or("evoker");
    let staged = parent.join(format!(".{name}.new.{}", process::id()));
    fs::copy(src, &staged).map_err(|err| {
        format!(
            "no se pudo preparar el binario en `{}`: {err}",
            staged.display()
        )
    })?;
    fs::set_permissions(&staged, Permissions::from_mode(0o755))
        .map_err(|err| format!("no se pudieron fijar permisos 0755: {err}"))?;
    if let Err(err) = fs::rename(&staged, dst) {
        let _ = fs::remove_file(&staged);
        return Err(format!(
            "no se pudo reemplazar `{}` atómicamente: {err}",
            dst.display()
        ));
    }
    Ok(())
}

fn https_get_bytes(url: &str, timeout: Duration, max_bytes: usize) -> Result<Vec<u8>, String> {
    validate_https_url(url).map_err(|err| err.to_string())?;

    #[allow(deprecated)]
    let crypto = Arc::new(rustls::crypto::ring::default_provider());
    let tls = TlsConfig::builder()
        .provider(TlsProvider::Rustls)
        .root_certs(RootCerts::WebPki)
        .unversioned_rustls_crypto_provider(crypto)
        .build();

    let agent: Agent = Agent::config_builder()
        .timeout_global(Some(timeout))
        .user_agent(format!("evoker-shell/{}", env!("CARGO_PKG_VERSION")))
        .https_only(true)
        .http_status_as_error(false)
        .tls_config(tls)
        .build()
        .into();

    let response = agent
        .get(url)
        .header("Accept", "application/vnd.github+json")
        .call()
        .map_err(|err| err.to_string())?;

    let status = response.status().as_u16();
    if !(200..300).contains(&status) {
        return Err(format!("HTTP {status} desde `{url}`"));
    }

    let reader = response.into_body().into_reader();
    read_bounded_body(reader.take(u64::MAX), max_bytes).map_err(|err| err.to_string())
}

fn stdin_is_tty() -> bool {
    // SAFETY: `isatty` is thread-safe and only queries whether fd 0 is a TTY.
    unsafe { libc::isatty(libc::STDIN_FILENO) == 1 }
}

fn is_affirmative(reply: &str) -> bool {
    matches!(
        reply.trim().to_ascii_lowercase().as_str(),
        "s" | "si" | "sí" | "y" | "yes"
    )
}

#[cfg(test)]
mod tests {
    use super::{
        SemVer, is_affirmative, is_newer_version, parse_release_json, parse_semver,
        parse_sha256_for_file, select_release_assets,
    };

    #[test]
    fn parses_and_compares_semver_tags() {
        assert_eq!(
            parse_semver("v0.2.3"),
            Some(SemVer {
                major: 0,
                minor: 2,
                patch: 3
            })
        );
        assert_eq!(
            parse_semver("0.3.0-rc1"),
            Some(SemVer {
                major: 0,
                minor: 3,
                patch: 0
            })
        );
        assert_eq!(parse_semver("not-a-version"), None);
        assert_eq!(is_newer_version("0.2.2", "v0.2.3"), Some(true));
        assert_eq!(is_newer_version("0.2.2", "v0.2.2"), Some(false));
        assert_eq!(is_newer_version("0.2.3", "v0.2.2"), Some(false));
    }

    #[test]
    fn parses_release_json_and_selects_assets_and_sha256() -> Result<(), String> {
        let json = br#"{
            "tag_name": "v0.2.3",
            "html_url": "https://github.com/Imperiumjervi/evoker-shell/releases/tag/v0.2.3",
            "assets": [
                {
                    "name": "evoker-v0.2.3-linux-x86_64.tar.gz",
                    "browser_download_url": "https://github.com/Imperiumjervi/evoker-shell/releases/download/v0.2.3/evoker-v0.2.3-linux-x86_64.tar.gz"
                },
                {
                    "name": "SHA256SUMS.txt",
                    "browser_download_url": "https://github.com/Imperiumjervi/evoker-shell/releases/download/v0.2.3/SHA256SUMS.txt"
                }
            ]
        }"#;
        let release = parse_release_json(json)?;
        let assets = select_release_assets(&release, "x86_64")
            .ok_or_else(|| "missing x86_64 assets".to_owned())?;
        assert_eq!(assets.archive_name, "evoker-v0.2.3-linux-x86_64.tar.gz");
        assert!(select_release_assets(&release, "aarch64").is_none());

        // Reject unpinned URLs and path traversal archive names.
        let hostile_url = br#"{
            "tag_name": "v0.2.3",
            "html_url": "https://github.com/Imperiumjervi/evoker-shell/releases/tag/v0.2.3",
            "assets": [
                {
                    "name": "evoker-v0.2.3-linux-x86_64.tar.gz",
                    "browser_download_url": "https://evil.example/evoker-v0.2.3-linux-x86_64.tar.gz"
                },
                {
                    "name": "SHA256SUMS.txt",
                    "browser_download_url": "https://github.com/Imperiumjervi/evoker-shell/releases/download/v0.2.3/SHA256SUMS.txt"
                }
            ]
        }"#;
        assert!(select_release_assets(&parse_release_json(hostile_url)?, "x86_64").is_none());

        let traversal = br#"{
            "tag_name": "v0.2.3",
            "html_url": "https://github.com/Imperiumjervi/evoker-shell/releases/tag/v0.2.3",
            "assets": [
                {
                    "name": "evoker-../../evil-linux-x86_64.tar.gz",
                    "browser_download_url": "https://github.com/Imperiumjervi/evoker-shell/releases/download/v0.2.3/evoker-v0.2.3-linux-x86_64.tar.gz"
                },
                {
                    "name": "SHA256SUMS.txt",
                    "browser_download_url": "https://github.com/Imperiumjervi/evoker-shell/releases/download/v0.2.3/SHA256SUMS.txt"
                }
            ]
        }"#;
        assert!(select_release_assets(&parse_release_json(traversal)?, "x86_64").is_none());

        let sums = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa  evoker-v0.2.3-linux-x86_64.tar.gz\n";
        assert_eq!(
            parse_sha256_for_file(sums, assets.archive_name),
            Some("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa".to_owned())
        );
        assert_eq!(
            parse_sha256_for_file(
                "short  evoker-v0.2.3-linux-x86_64.tar.gz",
                assets.archive_name
            ),
            None
        );
        assert!(is_affirmative("s"));
        assert!(is_affirmative("Sí\n"));
        assert!(!is_affirmative("n"));
        Ok(())
    }

    #[test]
    fn find_extracted_binary_rejects_symlinks_and_accepts_regular_files() -> Result<(), String> {
        use std::{fs, process};

        let base = std::env::temp_dir().join(format!("evoker-upd-sym-{}", process::id()));
        let _ = fs::remove_dir_all(&base);
        let extract = base.join("extract");
        fs::create_dir_all(&extract).map_err(|e| e.to_string())?;
        let outside = base.join("outside-bin");
        fs::write(&outside, b"#!/bin/sh\n").map_err(|e| e.to_string())?;
        std::os::unix::fs::symlink(&outside, extract.join("evoker")).map_err(|e| e.to_string())?;
        assert!(
            super::find_extracted_evoker_binary(&extract).is_err(),
            "symlinked evoker binary must be rejected"
        );
        fs::remove_file(extract.join("evoker")).map_err(|e| e.to_string())?;
        fs::write(extract.join("evoker"), b"regular-bin").map_err(|e| e.to_string())?;
        let found = super::find_extracted_evoker_binary(&extract)?;
        assert_eq!(found, extract.join("evoker"));
        let _ = fs::remove_dir_all(&base);
        Ok(())
    }

    #[test]
    fn maybe_update_installed_walls_only_updates_when_already_installed() -> Result<(), String> {
        use std::os::unix::fs::PermissionsExt as _;
        use std::{fs, process};

        let base = std::env::temp_dir().join(format!("evoker-upd-walls-{}", process::id()));
        let _ = fs::remove_dir_all(&base);
        let extract = base.join("extract/evoker-v0.4.1-linux-x86_64");
        let bin_dir = base.join("bin");
        fs::create_dir_all(&extract).map_err(|e| e.to_string())?;
        fs::create_dir_all(&bin_dir).map_err(|e| e.to_string())?;

        let new_walls = extract.join("evoker-walls");
        fs::write(&new_walls, "#!/bin/sh\necho 'evoker-walls 0.4.1'\n")
            .map_err(|e| e.to_string())?;
        let target = bin_dir.join("evoker-walls");

        // Not installed yet -> must NOT install it.
        assert!(!super::maybe_update_installed_walls(
            &base.join("extract"),
            &target
        )?);
        assert!(!target.exists());

        // Already installed -> must update atomically with 0755 permissions.
        fs::write(&target, "#!/bin/sh\necho 'evoker-walls 0.4.0'\n").map_err(|e| e.to_string())?;
        assert!(super::maybe_update_installed_walls(
            &base.join("extract"),
            &target
        )?);
        assert_eq!(
            fs::metadata(&target)
                .map_err(|e| e.to_string())?
                .permissions()
                .mode()
                & 0o777,
            0o755
        );
        let content = fs::read_to_string(&target).map_err(|e| e.to_string())?;
        assert!(content.contains("0.4.1"));

        let _ = fs::remove_dir_all(&base);
        Ok(())
    }
}
