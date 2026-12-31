//! Fixed-path `cosmic-text` font loading (no system scan), ligature disabling, and glyph rasterization.

use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use cosmic_text::{
    Attrs, Buffer, Color as CosmicColor, Family, FeatureTag, FontFeatures, FontSystem, Metrics,
    Shaping, SwashCache, Wrap, fontdb,
};
#[cfg(test)]
use evoker_core::config::FONT_PRIMARY_PATH;
use evoker_core::config::{FONT_FALLBACK_NERD_PATH, FONT_FALLBACK_NL_PATH, FONT_SIZE_DEFAULT};
use evoker_core::palette::Rgb;

/// Optional system CJK fallback font files checked in order without scanning system directories.
const CJK_FALLBACK_FONT_PATHS: [&str; 5] = [
    "/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc",
    "/usr/share/fonts/google-noto-sans-cjk-vf-fonts/NotoSansCJK-VF.ttc",
    "/usr/share/fonts/google-noto-cjk/NotoSansCJK-Regular.ttc",
    "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
    "/usr/share/fonts/noto/NotoSansCJK-Regular.ttc",
];

/// Single failed font-loading attempt recorded during fixed-path resolution.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FontAttempt {
    pub path: PathBuf,
    pub reason: String,
}

impl fmt::Display for FontAttempt {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} [{}]", self.path.display(), self.reason)
    }
}

/// Typed errors returned when resolving or loading the fixed Evoker font set.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum FontError {
    /// None of the candidate font paths existed or contained a valid font face.
    #[error("unable to load any configured font ({})", format_attempts(.attempts))]
    NoUsableFont { attempts: Vec<FontAttempt> },
}

fn format_attempts(attempts: &[FontAttempt]) -> String {
    if attempts.is_empty() {
        return "no candidate paths provided".to_owned();
    }
    let parts: Vec<String> = attempts.iter().map(ToString::to_string).collect();
    format!("tried: {}", parts.join(", "))
}

/// Fixed cross-distro fallback font paths (Gentoo, Debian/Ubuntu, Fedora, Void).
/// No global fontconfig scanning is performed.
const DISTRO_FONT_FALLBACK_PATHS: &[&str] = &[
    "/usr/share/fonts/jetbrains-mono/JetBrainsMono-Regular.ttf",
    "/usr/share/fonts/jetbrains-mono/JetBrainsMonoNL-Regular.ttf",
    "/usr/share/fonts/truetype/jetbrains-mono/JetBrainsMono-Regular.ttf",
    "/usr/share/fonts/truetype/jetbrains-mono/JetBrainsMonoNL-Regular.ttf",
    "/usr/share/fonts/jetbrains-mono-fonts-all/JetBrainsMono-Regular.ttf",
    "/usr/share/fonts/jetbrains-mono-fonts/JetBrainsMono-Regular.ttf",
    "/usr/share/fonts/TTF/DejaVuSansMono.ttf",
    "/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf",
    "/usr/share/fonts/dejavu/DejaVuSansMono.ttf",
];

/// Builds the ordered candidate list starting with `configured_primary`, followed by
/// fixed JetBrains Mono and cross-distro monospace fallback paths.
#[must_use]
pub fn candidate_font_paths(configured_primary: &Path) -> Vec<PathBuf> {
    let mut out = Vec::with_capacity(3 + DISTRO_FONT_FALLBACK_PATHS.len());
    out.push(configured_primary.to_path_buf());
    for path in [FONT_FALLBACK_NL_PATH, FONT_FALLBACK_NERD_PATH]
        .into_iter()
        .chain(DISTRO_FONT_FALLBACK_PATHS.iter().copied())
    {
        let pb = PathBuf::from(path);
        if !out.contains(&pb) {
            out.push(pb);
        }
    }
    out
}

/// Pure candidate resolver: evaluates `try_load` in strict candidate order and returns
/// the first `(resolved_path, output)` pair or a typed `FontError::NoUsableFont` with all reasons.
pub fn resolve_font_candidate<P, T, F>(
    candidates: &[P],
    mut try_load: F,
) -> Result<(PathBuf, T), FontError>
where
    P: AsRef<Path>,
    F: FnMut(&Path) -> Result<T, String>,
{
    let mut attempts = Vec::with_capacity(candidates.len());
    for candidate in candidates {
        let path = candidate.as_ref();
        match try_load(path) {
            Ok(value) => return Ok((path.to_path_buf(), value)),
            Err(reason) => attempts.push(FontAttempt {
                path: path.to_path_buf(),
                reason,
            }),
        }
    }
    Err(FontError::NoUsableFont { attempts })
}

/// Pure boolean font-path selector testable with an injected predicate (no filesystem or env mutation).
#[cfg(test)]
pub fn resolve_font_path<P, F>(candidates: &[P], mut is_available: F) -> Result<PathBuf, FontError>
where
    P: AsRef<Path>,
    F: FnMut(&Path) -> bool,
{
    resolve_font_candidate(candidates, |path| {
        if is_available(path) {
            Ok(())
        } else {
            Err("not found".to_owned())
        }
    })
    .map(|(path, ())| path)
}

/// Returns OpenType feature settings with ligatures disabled (`calt=0`, `liga=0`, `clig=0`, `dlig=0`)
/// so ASCII emoticons such as `</3` never merge into programming ligatures.
#[must_use]
pub fn no_ligature_features() -> FontFeatures {
    let mut features = FontFeatures::new();
    features.disable(FeatureTag::CONTEXTUAL_ALTERNATES);
    features.disable(FeatureTag::STANDARD_LIGATURES);
    features.disable(FeatureTag::CONTEXTUAL_LIGATURES);
    features.disable(FeatureTag::DISCRETIONARY_LIGATURES);
    features
}

/// Inspection summary of a single shaped glyph produced by `cosmic-text`.
#[cfg(test)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ShapedGlyph {
    pub glyph_id: u16,
    pub start: usize,
    pub end: usize,
}

/// Prepared single-line `cosmic-text` buffer paired with its measured pixel dimensions.
pub struct ShapedLine {
    buffer: Buffer,
    pub width_px: u32,
    pub height_px: u32,
}

/// Isolated `cosmic-text` engine backed exclusively by one explicitly loaded font file.
pub struct TextEngine {
    font_system: FontSystem,
    swash_cache: SwashCache,
    swash_ops: u32,
    cjk_loaded: bool,
    measure_buf: Buffer,
    no_ligatures: FontFeatures,
    loaded_path: PathBuf,
    family_name: String,
    font_size_px: f32,
    line_height_px: f32,
}

impl TextEngine {
    /// Loads the configured primary font or falls back through the fixed JetBrains Mono table,
    /// logging the exact loaded path to `log`.
    pub fn load(
        configured_primary: &Path,
        font_size_px: f32,
        log: &mut dyn io::Write,
    ) -> Result<Self, FontError> {
        let candidates = candidate_font_paths(configured_primary);
        Self::load_from_candidates(&candidates, font_size_px, log)
    }

    /// Loads using the default primary font path and default font size.
    #[cfg(test)]
    pub fn load_default(log: &mut dyn io::Write) -> Result<Self, FontError> {
        Self::load(
            Path::new(FONT_PRIMARY_PATH),
            f32::from(FONT_SIZE_DEFAULT),
            log,
        )
    }

    /// Loads the first readable, valid font file from `candidates` into an empty `fontdb::Database`
    /// without scanning any system font directories, and logs the chosen path to `log`.
    pub fn load_from_candidates<P: AsRef<Path>>(
        candidates: &[P],
        font_size_px: f32,
        log: &mut dyn io::Write,
    ) -> Result<Self, FontError> {
        let (loaded_path, (db, family_name)) = resolve_font_candidate(candidates, |path| {
            let bytes = fs::read(path).map_err(|err| err.to_string())?;
            let mut db = fontdb::Database::new();
            db.load_font_data(bytes);

            let Some(face) = db.faces().next() else {
                return Err("file contains no valid font faces".to_owned());
            };

            let family_name = face
                .families
                .first()
                .map_or_else(|| "JetBrains Mono".to_owned(), |(name, _)| name.clone());
            db.set_monospace_family(&family_name);
            db.set_sans_serif_family(&family_name);
            db.set_serif_family(&family_name);
            Ok((db, family_name))
        })?;

        let font_system = FontSystem::new_with_locale_and_db("en-US".to_owned(), db);
        let sanitized_size = if font_size_px.is_finite() && font_size_px >= 1.0 {
            font_size_px
        } else {
            f32::from(FONT_SIZE_DEFAULT)
        };
        let line_height_px = (sanitized_size * 1.25).ceil();

        let mut measure_buf = Buffer::new_empty(Metrics::new(sanitized_size, line_height_px));
        measure_buf.set_wrap(Wrap::None);
        measure_buf.set_size(None, None);

        let engine = Self {
            font_system,
            swash_cache: SwashCache::new(),
            swash_ops: 0,
            cjk_loaded: false,
            measure_buf,
            no_ligatures: no_ligature_features(),
            loaded_path,
            family_name,
            font_size_px: sanitized_size,
            line_height_px,
        };

        let _ = writeln!(
            log,
            "{}: loaded font {} (family `{}`, calt=0 liga=0)",
            evoker_core::APP_ID,
            engine.loaded_path().display(),
            engine.family_name
        );

        Ok(engine)
    }

    /// Exact filesystem path of the loaded font file.
    #[must_use]
    pub fn loaded_path(&self) -> &Path {
        &self.loaded_path
    }

    /// Lazily loads CJK fallback fonts only when actual CJK/Kana/Hangul characters appear
    /// (~4.6 MiB RSS / 19 MiB mapping saved when rendering ASCII, box-drawing, and Latin text).
    fn ensure_cjk_for(&mut self, text: &str) {
        if !self.cjk_loaded && super::contains_cjk(text) {
            self.cjk_loaded = true;
            load_optional_cjk_fallback(self.font_system.db_mut(), &CJK_FALLBACK_FONT_PATHS);
        }
    }

    fn bump_swash_cache(&mut self) {
        self.swash_ops = self.swash_ops.saturating_add(1);
        if self.swash_ops >= 2048 {
            self.swash_cache = SwashCache::new();
            self.swash_ops = 0;
        }
    }

    /// Returns `true` if the loaded font face has a non-`.notdef` glyph for `ch`.
    #[must_use]
    pub fn has_glyph(&mut self, ch: char) -> bool {
        let mut buf = [0u8; 4];
        let _ = self.measure_line_width(ch.encode_utf8(&mut buf));
        self.measure_buf
            .layout_runs()
            .flat_map(|r| r.glyphs.iter())
            .any(|g| g.glyph_id != 0)
    }

    /// Measures shaped width of `text` using the internal scratch `Buffer`.
    pub fn measure_line_width(&mut self, text: &str) -> u32 {
        if text.is_empty() {
            return 0;
        }
        self.ensure_cjk_for(text);
        self.measure_buf
            .set_metrics(Metrics::new(self.font_size_px, self.line_height_px));
        let attrs = Attrs::new()
            .family(Family::Name(&self.family_name))
            .font_features(self.no_ligatures.clone());
        self.measure_buf
            .set_text(text, &attrs, Shaping::Advanced, None);
        self.measure_buf
            .shape_until_scroll(&mut self.font_system, false);
        let max_run_w = self
            .measure_buf
            .layout_runs()
            .map(|run| run.line_w)
            .fold(0.0_f32, f32::max);
        float_to_u32_ceil(max_run_w)
    }

    /// Shapes and rasterizes a single line directly using the reusable scratch `Buffer`
    /// (zero per-call `cosmic_text::Buffer` heap allocation). Returns shaped width in pixels.
    #[allow(clippy::too_many_arguments)]
    pub fn rasterize_line_in_band<F>(
        &mut self,
        text: &str,
        font_size_px: Option<f32>,
        origin_x: i32,
        band_y: i32,
        band_height: u32,
        fg: Rgb,
        mut plot: F,
    ) -> u32
    where
        F: FnMut(i32, i32, u8),
    {
        if band_height == 0 || text.is_empty() {
            return 0;
        }
        self.ensure_cjk_for(text);
        let size_px = font_size_px
            .filter(|s| s.is_finite() && *s >= 1.0)
            .unwrap_or(self.font_size_px);
        let line_height_px = if (size_px - self.font_size_px).abs() < f32::EPSILON {
            self.line_height_px
        } else {
            (size_px * 1.25).ceil()
        };
        self.measure_buf
            .set_metrics(Metrics::new(size_px, line_height_px));
        let attrs = Attrs::new()
            .family(Family::Name(&self.family_name))
            .font_features(self.no_ligatures.clone());
        self.measure_buf
            .set_text(text, &attrs, Shaping::Advanced, None);
        self.measure_buf
            .shape_until_scroll(&mut self.font_system, false);

        let max_run_w = self
            .measure_buf
            .layout_runs()
            .map(|run| run.line_w)
            .fold(0.0_f32, f32::max);
        let width_px = float_to_u32_ceil(max_run_w);
        let height_px = float_to_u32_ceil(line_height_px);
        let origin_y = super::center_y_in_band(band_y, band_height, height_px);

        self.bump_swash_cache();
        let base_color = CosmicColor::rgb(fg.r, fg.g, fg.b);
        self.measure_buf.draw(
            &mut self.font_system,
            &mut self.swash_cache,
            base_color,
            |gx, gy, w, h, color| {
                let alpha = color.a();
                if alpha == 0 || w == 0 || h == 0 {
                    return;
                }
                let (Some(px_start), Some(py_start), Ok(w_i32), Ok(h_i32)) = (
                    origin_x.checked_add(gx),
                    origin_y.checked_add(gy),
                    i32::try_from(w),
                    i32::try_from(h),
                ) else {
                    return;
                };
                for dy in 0..h_i32 {
                    let Some(py) = py_start.checked_add(dy) else {
                        continue;
                    };
                    for dx in 0..w_i32 {
                        let Some(px) = px_start.checked_add(dx) else {
                            continue;
                        };
                        plot(px, py, alpha);
                    }
                }
            },
        );
        width_px
    }

    /// Shapes a single unwrapped line of text with ligatures disabled (`calt=0`, `liga=0`).
    pub fn shape_line(&mut self, text: &str) -> ShapedLine {
        self.shape_line_sized(text, self.font_size_px)
    }

    /// Shapes a single unwrapped line of text at an explicit `font_size_px` (clamped to `>= 1.0`).
    pub fn shape_line_sized(&mut self, text: &str, font_size_px: f32) -> ShapedLine {
        self.ensure_cjk_for(text);
        let size_px = if font_size_px.is_finite() && font_size_px >= 1.0 {
            font_size_px
        } else {
            self.font_size_px
        };
        let line_height_px = if (size_px - self.font_size_px).abs() < f32::EPSILON {
            self.line_height_px
        } else {
            (size_px * 1.25).ceil()
        };

        let mut buffer = Buffer::new_empty(Metrics::new(size_px, line_height_px));
        buffer.set_wrap(Wrap::None);
        buffer.set_size(None, None);

        let attrs = Attrs::new()
            .family(Family::Name(&self.family_name))
            .font_features(self.no_ligatures.clone());
        buffer.set_text(text, &attrs, Shaping::Advanced, None);
        buffer.shape_until_scroll(&mut self.font_system, false);

        let max_run_w = buffer
            .layout_runs()
            .map(|run| run.line_w)
            .fold(0.0_f32, f32::max);
        let width_px = float_to_u32_ceil(max_run_w);
        let height_px = float_to_u32_ceil(line_height_px);

        ShapedLine {
            buffer,
            width_px,
            height_px,
        }
    }

    /// Shapes `text` with ligatures disabled and returns the resulting glyphs in visual order.
    #[cfg(test)]
    pub fn shape_glyphs(&mut self, text: &str) -> Vec<ShapedGlyph> {
        let shaped = self.shape_line(text);
        let mut glyphs = Vec::new();
        for run in shaped.buffer.layout_runs() {
            for glyph in run.glyphs {
                glyphs.push(ShapedGlyph {
                    glyph_id: glyph.glyph_id,
                    start: glyph.start,
                    end: glyph.end,
                });
            }
        }
        glyphs
    }

    /// Rasterizes a previously shaped line, invoking `plot(x, y, coverage_alpha)` for each
    /// non-transparent glyph pixel offset from `(origin_x, origin_y)`.
    pub fn rasterize_shaped<F>(
        &mut self,
        shaped: &mut ShapedLine,
        origin_x: i32,
        origin_y: i32,
        fg: Rgb,
        mut plot: F,
    ) where
        F: FnMut(i32, i32, u8),
    {
        self.bump_swash_cache();
        let base_color = CosmicColor::rgb(fg.r, fg.g, fg.b);
        shaped.buffer.draw(
            &mut self.font_system,
            &mut self.swash_cache,
            base_color,
            |gx, gy, w, h, color| {
                let alpha = color.a();
                if alpha == 0 || w == 0 || h == 0 {
                    return;
                }
                let (Some(px_start), Some(py_start), Ok(w_i32), Ok(h_i32)) = (
                    origin_x.checked_add(gx),
                    origin_y.checked_add(gy),
                    i32::try_from(w),
                    i32::try_from(h),
                ) else {
                    return;
                };
                for dy in 0..h_i32 {
                    let Some(py) = py_start.checked_add(dy) else {
                        continue;
                    };
                    for dx in 0..w_i32 {
                        if let Some(px) = px_start.checked_add(dx) {
                            plot(px, py, alpha);
                        }
                    }
                }
            },
        );
    }
}

/// Optionally loads the first readable CJK fallback font file into `db` without scanning system
/// font directories. Failures or missing files are ignored so startup never fails without CJK fonts.
fn load_optional_cjk_fallback(db: &mut fontdb::Database, candidates: &[&str]) -> Option<PathBuf> {
    for raw_path in candidates {
        let path = Path::new(raw_path);
        if !path.is_file() {
            continue;
        }
        let before = db.faces().count();
        if db.load_font_file(path).is_ok() && db.faces().count() > before {
            return Some(path.to_path_buf());
        }
    }
    None
}

#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn float_to_u32_ceil(value: f32) -> u32 {
    if !value.is_finite() || value <= 0.0 {
        return 0;
    }
    let ceiled = value.ceil();
    if ceiled >= u32::MAX as f32 {
        u32::MAX
    } else {
        ceiled as u32
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{SystemTime, UNIX_EPOCH};

    static TEMP_SEQ: AtomicU64 = AtomicU64::new(0);

    struct TempCleanup {
        files: Vec<PathBuf>,
        dirs: Vec<PathBuf>,
    }

    impl TempCleanup {
        fn new() -> Self {
            Self {
                files: Vec::new(),
                dirs: Vec::new(),
            }
        }
    }

    impl Drop for TempCleanup {
        fn drop(&mut self) {
            for f in self.files.iter().rev() {
                let _ = fs::remove_file(f);
            }
            for d in self.dirs.iter().rev() {
                let _ = fs::remove_dir(d);
            }
        }
    }

    fn unique_tmp_dir(tag: &str) -> PathBuf {
        let nanos = match SystemTime::now().duration_since(UNIX_EPOCH) {
            Ok(d) => d.as_nanos(),
            Err(_) => 0,
        };
        let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
        PathBuf::from(format!(
            "/tmp/evoker-font-test-{tag}-{}-{nanos}-{seq}",
            process::id()
        ))
    }

    fn existing_system_jetbrains_font() -> Option<PathBuf> {
        [
            FONT_PRIMARY_PATH,
            FONT_FALLBACK_NL_PATH,
            FONT_FALLBACK_NERD_PATH,
        ]
        .into_iter()
        .map(PathBuf::from)
        .find(|p| p.is_file())
    }

    #[test]
    fn pure_resolution_picks_primary_then_fallbacks_then_clean_error() {
        let candidates = [
            Path::new("/synthetic/fonts/primary.ttf"),
            Path::new("/synthetic/fonts/fallback1-nl.ttf"),
            Path::new("/synthetic/fonts/fallback2-nerd.ttf"),
        ];

        // 1. Primary present -> selects primary.
        let picked_primary = resolve_font_path(&candidates, |_| true);
        assert_eq!(
            picked_primary,
            Ok(PathBuf::from("/synthetic/fonts/primary.ttf"))
        );

        // 2. Primary missing, backup 1 present -> selects backup 1.
        let picked_fb1 = resolve_font_path(&candidates, |p| {
            p == Path::new("/synthetic/fonts/fallback1-nl.ttf")
        });
        assert_eq!(
            picked_fb1,
            Ok(PathBuf::from("/synthetic/fonts/fallback1-nl.ttf"))
        );

        // 3. Primary and backup 1 missing, backup 2 present -> selects backup 2.
        let picked_fb2 = resolve_font_path(&candidates, |p| {
            p == Path::new("/synthetic/fonts/fallback2-nerd.ttf")
        });
        assert_eq!(
            picked_fb2,
            Ok(PathBuf::from("/synthetic/fonts/fallback2-nerd.ttf"))
        );

        // 4. All missing -> returns typed error listing all 3 attempts.
        let all_missing = resolve_font_path(&candidates, |_| false);
        match all_missing {
            Err(FontError::NoUsableFont { ref attempts }) => {
                assert_eq!(attempts.len(), 3);
                assert_eq!(attempts[0].path, Path::new("/synthetic/fonts/primary.ttf"));
                assert_eq!(
                    attempts[1].path,
                    Path::new("/synthetic/fonts/fallback1-nl.ttf")
                );
                assert_eq!(
                    attempts[2].path,
                    Path::new("/synthetic/fonts/fallback2-nerd.ttf")
                );
            }
            Ok(unexpected) => panic!("expected NoUsableFont error, got {unexpected:?}"),
        }
    }

    #[test]
    fn load_from_candidates_fails_cleanly_when_all_missing_or_corrupt() -> io::Result<()> {
        let dir = unique_tmp_dir("missing-all");
        fs::create_dir_all(&dir)?;
        let corrupt = dir.join("corrupt.ttf");
        fs::write(&corrupt, b"not a valid truetype font")?;

        let mut cleanup = TempCleanup::new();
        cleanup.dirs.push(dir.clone());
        cleanup.files.push(corrupt.clone());

        let candidates = [
            dir.join("missing-primary.ttf"),
            corrupt,
            dir.join("missing-nerd.ttf"),
        ];

        let mut log_buf = Vec::new();
        let result = TextEngine::load_from_candidates(&candidates, 11.0, &mut log_buf);
        match result {
            Err(FontError::NoUsableFont { attempts }) => {
                assert_eq!(attempts.len(), 3);
                assert!(attempts[1].reason.contains("no valid font faces"));
            }
            Ok(_) => panic!("expected error when all candidates are missing or invalid"),
        }
        assert!(log_buf.is_empty());
        Ok(())
    }

    #[test]
    fn real_font_loading_tests_primary_backup1_backup2_in_temp_dir() -> io::Result<()> {
        let Some(source_font) = existing_system_jetbrains_font() else {
            return Ok(());
        };

        let dir = unique_tmp_dir("real-load");
        fs::create_dir_all(&dir)?;
        let p_primary = dir.join("slot0-primary.ttf");
        let p_fb1 = dir.join("slot1-nl.ttf");
        let p_fb2 = dir.join("slot2-nerd.ttf");

        let mut cleanup = TempCleanup::new();
        cleanup.dirs.push(dir);
        cleanup.files.push(p_primary.clone());
        cleanup.files.push(p_fb1.clone());
        cleanup.files.push(p_fb2.clone());

        let candidates = [p_primary.clone(), p_fb1.clone(), p_fb2.clone()];

        // Only backup 2 exists -> loads backup 2 and logs exact path.
        fs::copy(&source_font, &p_fb2)?;
        let mut log2 = Vec::new();
        let eng2 = match TextEngine::load_from_candidates(&candidates, 11.0, &mut log2) {
            Ok(engine) => engine,
            Err(err) => panic!("backup 2 should load: {err}"),
        };
        assert_eq!(eng2.loaded_path(), p_fb2.as_path());
        assert!(eng2.font_system.db().faces().count() >= 1);
        assert!(String::from_utf8_lossy(&log2).contains(&p_fb2.display().to_string()));

        // Backup 1 also appears -> prefers backup 1 over backup 2.
        fs::copy(&source_font, &p_fb1)?;
        let mut log1 = Vec::new();
        let eng1 = match TextEngine::load_from_candidates(&candidates, 11.0, &mut log1) {
            Ok(engine) => engine,
            Err(err) => panic!("backup 1 should load: {err}"),
        };
        assert_eq!(eng1.loaded_path(), p_fb1.as_path());
        assert!(String::from_utf8_lossy(&log1).contains(&p_fb1.display().to_string()));

        // Primary also appears -> prefers primary over backups.
        fs::copy(&source_font, &p_primary)?;
        let mut log0 = Vec::new();
        let eng0 = match TextEngine::load_from_candidates(&candidates, 11.0, &mut log0) {
            Ok(engine) => engine,
            Err(err) => panic!("primary should load: {err}"),
        };
        assert_eq!(eng0.loaded_path(), p_primary.as_path());
        assert!(String::from_utf8_lossy(&log0).contains(&p_primary.display().to_string()));

        Ok(())
    }

    #[test]
    fn broken_heart_ascii_emoticon_produces_three_unligated_glyphs() {
        let primary = Path::new(FONT_PRIMARY_PATH);
        let fallback_nl = Path::new(FONT_FALLBACK_NL_PATH);
        let fallback_nerd = Path::new(FONT_FALLBACK_NERD_PATH);
        if !primary.is_file() && !fallback_nl.is_file() && !fallback_nerd.is_file() {
            return;
        }

        // Test specifically against JetBrainsMono-Regular.ttf (which HAS `</` calt ligatures!)
        // whenever present, falling back to whichever fixed JetBrains Mono file is installed.
        let mut log = Vec::new();
        let mut engine = match TextEngine::load(primary, 12.0, &mut log) {
            Ok(eng) => eng,
            Err(err) => panic!("failed to load local JetBrains Mono font: {err}"),
        };

        let glyphs = engine.shape_glyphs("</3");
        assert_eq!(
            glyphs.len(),
            3,
            "`</3` must produce 3 separate glyphs without ligature merging"
        );

        let lt_only = engine.shape_glyphs("<");
        let slash_only = engine.shape_glyphs("/");
        let three_only = engine.shape_glyphs("3");
        assert_eq!(lt_only.len(), 1);
        assert_eq!(slash_only.len(), 1);
        assert_eq!(three_only.len(), 1);

        // Verify every glyph ID in `</3` matches the standalone character glyph ID
        // (proving JetBrains Mono's `</` contextual alternate / ligature was NOT applied).
        assert_ne!(glyphs[0].glyph_id, 0);
        assert_ne!(glyphs[1].glyph_id, 0);
        assert_ne!(glyphs[2].glyph_id, 0);
        assert_eq!(glyphs[0].glyph_id, lt_only[0].glyph_id);
        assert_eq!(glyphs[1].glyph_id, slash_only[0].glyph_id);
        assert_eq!(glyphs[2].glyph_id, three_only[0].glyph_id);
        assert_ne!(glyphs[0].glyph_id, glyphs[1].glyph_id);
        assert_ne!(glyphs[1].glyph_id, glyphs[2].glyph_id);
        assert_ne!(glyphs[0].glyph_id, glyphs[2].glyph_id);
        assert_eq!((glyphs[0].start, glyphs[0].end), (0, 1));
        assert_eq!((glyphs[1].start, glyphs[1].end), (1, 2));
        assert_eq!((glyphs[2].start, glyphs[2].end), (2, 3));
    }

    #[test]
    fn cjk_text_shapes_without_notdef_when_cjk_fallback_is_present() {
        let Some(primary) = existing_system_jetbrains_font() else {
            return;
        };
        if !CJK_FALLBACK_FONT_PATHS
            .iter()
            .any(|p| Path::new(p).is_file())
        {
            return;
        }

        let mut log = Vec::new();
        let mut engine = match TextEngine::load(&primary, 12.0, &mut log) {
            Ok(eng) => eng,
            Err(err) => panic!("failed to load JetBrains Mono with CJK fallback: {err}"),
        };

        let sample = "Ado - うっせぇわ / 아이유";
        let glyphs = engine.shape_glyphs(sample);
        assert!(
            glyphs.len() >= 10,
            "expected shaped glyphs for `{sample}`, got {}",
            glyphs.len()
        );
        assert!(
            glyphs.iter().all(|g| g.glyph_id != 0),
            "found .notdef (glyph_id == 0) while shaping `{sample}`: {glyphs:?}"
        );
    }
}
