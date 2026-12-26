//! Minimal persistent shell state (`$XDG_STATE_HOME/evoker/state.toml`) with atomic saves.

use std::fs::{self, OpenOptions};
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::process;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::config::EvokerPaths;
use crate::palette::{PaletteProfile, PaletteScheme};

static TMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Errors returned while loading or atomically saving [`ShellState`].
#[derive(Debug, Error)]
pub enum StateError {
    /// Target state file path had no parent directory.
    #[error("state file path `{path}` has no parent directory")]
    MissingParentDir { path: PathBuf },

    /// Failed reading, creating, syncing, or renaming a state file on disk.
    #[error("failed state I/O on `{path}`: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: io::Error,
    },

    /// Failed parsing `state.toml`.
    #[error("failed to parse state TOML: {0}")]
    TomlDecode(#[from] toml::de::Error),

    /// Failed serializing `state.toml`.
    #[error("failed to serialize state TOML: {0}")]
    TomlEncode(#[from] toml::ser::Error),
}

/// Persistent runtime state stored in `$XDG_STATE_HOME/evoker/state.toml`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ShellState {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_wallpaper: Option<PathBuf>,
    /// Do Not Disturb flag persisted across daemon restarts.
    #[serde(default)]
    pub dnd: bool,
    /// Optional Quick Panel / CLI light-or-dark override persisted across daemon restarts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub palette_scheme: Option<PaletteScheme>,
    /// Optional Quick Panel / CLI night-light toggle override persisted across daemon restarts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub night_light_enabled: Option<bool>,
    /// Optional CLI night-light temperature override (Kelvin) persisted across daemon restarts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub night_light_temp: Option<u16>,
    /// Optional CLI palette profile override persisted across daemon restarts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub palette_profile: Option<PaletteProfile>,
    /// User-favorited wallpaper paths persisted across gallery sessions.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub favorite_wallpapers: Vec<String>,
}

impl ShellState {
    /// Returns `true` when `path` is marked as a favorite wallpaper.
    #[must_use]
    pub fn is_favorite_wallpaper(&self, path: &Path) -> bool {
        let key = path.to_string_lossy();
        self.favorite_wallpapers.iter().any(|p| p == key.as_ref())
    }

    /// Toggles `path` in `favorite_wallpapers`, returning the new favorite state (`true` = favorited).
    pub fn toggle_favorite_wallpaper(&mut self, path: &Path) -> bool {
        let key = path.to_string_lossy().into_owned();
        if let Some(pos) = self.favorite_wallpapers.iter().position(|p| p == &key) {
            self.favorite_wallpapers.remove(pos);
            false
        } else {
            self.favorite_wallpapers.push(key);
            self.favorite_wallpapers.sort();
            self.favorite_wallpapers.dedup();
            true
        }
    }
    /// Parses a [`ShellState`] from a TOML string.
    pub fn from_toml_str(input: &str) -> Result<Self, StateError> {
        Ok(toml::from_str(input)?)
    }

    /// Serializes this [`ShellState`] to a TOML string.
    pub fn to_toml_string(&self) -> Result<String, StateError> {
        Ok(toml::to_string_pretty(self)?)
    }

    /// Reads and parses an existing state file at `path`.
    pub fn from_file(path: &Path) -> Result<Self, StateError> {
        let content = fs::read_to_string(path).map_err(|source| StateError::Io {
            path: path.to_path_buf(),
            source,
        })?;
        Self::from_toml_str(&content)
    }

    /// Loads `state.toml` from `paths.state_file()`, returning [`ShellState::default`] when
    /// the file does not exist yet.
    pub fn load(paths: &EvokerPaths) -> Result<Self, StateError> {
        let path = paths.state_file();
        match fs::read_to_string(&path) {
            Ok(content) => Self::from_toml_str(&content),
            Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(Self::default()),
            Err(source) => Err(StateError::Io { path, source }),
        }
    }

    /// Atomically saves `state.toml` at `paths.state_file()` via a same-directory temp file + rename.
    pub fn save(&self, paths: &EvokerPaths) -> Result<(), StateError> {
        self.save_to_file(&paths.state_file())
    }

    /// Atomically writes this [`ShellState`] to `path` (temp file in parent dir + `sync_all` + `rename`).
    pub fn save_to_file(&self, path: &Path) -> Result<(), StateError> {
        let parent = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .ok_or_else(|| StateError::MissingParentDir {
                path: path.to_path_buf(),
            })?;

        let serialized = self.to_toml_string()?;
        write_atomic_0600_in(parent, path, serialized.as_bytes()).map_err(|source| StateError::Io {
            path: path.to_path_buf(),
            source,
        })
    }
}

/// Atomically writes `data` to `path` via a unique `0o600` temp file (`O_EXCL`), `sync_all`, and `rename`.
pub fn write_atomic_0600(path: &Path, data: &[u8]) -> io::Result<()> {
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    write_atomic_0600_in(parent, path, data)
}

fn write_atomic_0600_in(parent: &Path, path: &Path, data: &[u8]) -> io::Result<()> {
    fs::create_dir_all(parent)?;
    let (tmp_path, mut tmp_file) = create_unique_temp_file(parent, path)?;

    let write_result = (|| -> io::Result<()> {
        tmp_file.write_all(data)?;
        tmp_file.sync_all()?;
        drop(tmp_file);
        fs::rename(&tmp_path, path)
    })();

    if let Err(source) = write_result {
        let _ = fs::remove_file(&tmp_path);
        return Err(source);
    }

    Ok(())
}

fn create_unique_temp_file(parent: &Path, target: &Path) -> io::Result<(PathBuf, fs::File)> {
    let base_name = target
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("state.toml");
    let pid = process::id();
    let nanos = match SystemTime::now().duration_since(UNIX_EPOCH) {
        Ok(d) => d.as_nanos(),
        Err(_) => 0,
    };

    for attempt in 0_u32..16 {
        let seq = TMP_COUNTER.fetch_add(1, Ordering::Relaxed);
        let candidate = parent.join(format!(".{base_name}.tmp.{pid}.{nanos}.{seq}.{attempt}"));
        let mut opts = OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt as _;
            opts.mode(0o600);
        }
        match opts.open(&candidate) {
            Ok(file) => return Ok((candidate, file)),
            Err(err) if err.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(source) => return Err(source),
        }
    }

    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "unable to allocate unique temporary file",
    ))
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::process;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{SystemTime, UNIX_EPOCH};

    use super::{ShellState, StateError};
    use crate::config::{EvokerPaths, XdgEnv};

    static TEST_COUNTER: AtomicU64 = AtomicU64::new(0);

    struct TempDirGuard {
        root: PathBuf,
    }

    impl TempDirGuard {
        fn new(label: &str) -> Self {
            let nanos = match SystemTime::now().duration_since(UNIX_EPOCH) {
                Ok(d) => d.as_nanos(),
                Err(_) => 0,
            };
            let seq = TEST_COUNTER.fetch_add(1, Ordering::Relaxed);
            let root = PathBuf::from(format!(
                "/tmp/evoker-state-test-{label}-{}-{nanos}-{seq}",
                process::id()
            ));
            Self { root }
        }
    }

    impl Drop for TempDirGuard {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }

    fn test_paths(root: &Path) -> Result<EvokerPaths, crate::config::ConfigError> {
        EvokerPaths::resolve(&XdgEnv {
            home: Some(root),
            config_home: Some(&root.join("cfg")),
            cache_home: Some(&root.join("cache")),
            data_home: Some(&root.join("data")),
            state_home: Some(&root.join("state")),
            runtime_dir: Some(&root.join("run")),
        })
    }

    #[test]
    fn shell_state_atomic_roundtrip_and_missing_default() -> Result<(), Box<dyn std::error::Error>>
    {
        let guard = TempDirGuard::new("roundtrip");
        let paths = test_paths(&guard.root)?;

        // Before saving, loading returns default without failing.
        let initial = ShellState::load(&paths)?;
        assert_eq!(initial, ShellState::default());

        // Atomic save and reload with a wallpaper path.
        let saved = ShellState {
            last_wallpaper: Some(PathBuf::from("/tmp/wallpapers/forest.webp")),
            dnd: true,
            palette_scheme: Some(crate::palette::PaletteScheme::Light),
            night_light_enabled: Some(true),
            night_light_temp: Some(3750),
            palette_profile: Some(crate::palette::PaletteProfile::Wide),
            favorite_wallpapers: vec!["/tmp/wallpapers/forest.webp".to_owned()],
        };
        saved.save(&paths)?;
        assert!(paths.state_file().is_file());

        let loaded = ShellState::load(&paths)?;
        assert_eq!(loaded, saved);
        assert!(loaded.is_favorite_wallpaper(Path::new("/tmp/wallpapers/forest.webp")));

        // Overwrite atomically with `None` and ensure no leftover `.tmp` files remain.
        let cleared = ShellState {
            last_wallpaper: None,
            dnd: false,
            palette_scheme: None,
            night_light_enabled: None,
            night_light_temp: None,
            palette_profile: None,
            favorite_wallpapers: Vec::new(),
        };
        cleared.save(&paths)?;
        assert_eq!(ShellState::load(&paths)?, cleared);

        for entry in fs::read_dir(&paths.state_dir)? {
            let entry = entry?;
            let name = entry.file_name();
            let name_str = name.to_string_lossy();
            assert!(
                !name_str.contains(".tmp."),
                "leftover temp file found: {name_str}"
            );
        }

        Ok(())
    }

    #[test]
    fn shell_state_rejects_invalid_toml_cleanly() -> Result<(), Box<dyn std::error::Error>> {
        let guard = TempDirGuard::new("invalid");
        let paths = test_paths(&guard.root)?;
        fs::create_dir_all(&paths.state_dir)?;
        fs::write(paths.state_file(), "last_wallpaper = [not valid toml\n")?;

        let err = ShellState::load(&paths);
        assert!(matches!(err, Err(StateError::TomlDecode(_))));

        fs::write(paths.state_file(), "unexpected_key = true\n")?;
        let unknown_err = ShellState::load(&paths);
        assert!(matches!(unknown_err, Err(StateError::TomlDecode(_))));

        Ok(())
    }

    #[test]
    fn shell_state_dnd_persistence_and_legacy_backcompat() -> Result<(), Box<dyn std::error::Error>>
    {
        let guard = TempDirGuard::new("dnd-backcompat");
        let paths = test_paths(&guard.root)?;
        fs::create_dir_all(&paths.state_dir)?;

        // Legacy Etapa 1-2 `state.toml` without `dnd` must parse cleanly with `dnd == false`.
        fs::write(
            paths.state_file(),
            "last_wallpaper = \"/tmp/wallpapers/legacy.png\"\n",
        )?;
        let legacy = ShellState::load(&paths)?;
        assert_eq!(
            legacy,
            ShellState {
                last_wallpaper: Some(PathBuf::from("/tmp/wallpapers/legacy.png")),
                dnd: false,
                palette_scheme: None,
                night_light_enabled: None,
                night_light_temp: None,
                palette_profile: None,
                favorite_wallpapers: Vec::new(),
            }
        );

        // Persisting `dnd = true` preserves `last_wallpaper` and roundtrips atomically.
        let updated = ShellState {
            dnd: true,
            ..legacy
        };
        updated.save(&paths)?;
        let reloaded = ShellState::load(&paths)?;
        assert_eq!(reloaded, updated);
        assert!(reloaded.dnd);

        Ok(())
    }
}
