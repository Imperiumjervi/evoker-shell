//! SNI key/service parsing, fallback badge generation, and 16 px monochrome icon decoding.

use super::*;

/// Builds the canonical key `"<bus_name><object_path>"` used by SNI watchers and Evoker.
#[must_use]
pub fn canonical_item_key(bus_name: &str, object_path: &str) -> String {
    format!("{bus_name}{object_path}")
}

/// Splits a canonical `"<bus_name><object_path>"` key back into `(bus_name, object_path)`.
#[must_use]
pub fn split_canonical_key(key: &str) -> Option<(&str, &str)> {
    let slash = key.find('/')?;
    if slash == 0 {
        return None;
    }
    Some((&key[..slash], &key[slash..]))
}

/// Parses an SNI registration string (`service`) plus optional D-Bus `sender` into
/// `(bus_name, object_path)`.
///
/// Handles all three conventions used in the wild:
/// 1. `"/StatusNotifierItem"` or `"/org/ayatana/NotificationItem/foo"` -> `(sender, service)`
/// 2. `":1.42"` or `"org.kde.StatusNotifierItem-123-1"` -> `(service, "/StatusNotifierItem")`
/// 3. `":1.42/org/ayatana/NotificationItem/foo"` -> `(":1.42", "/org/ayatana/NotificationItem/foo")`
#[must_use]
pub fn parse_sni_service(service: &str, sender: Option<&str>) -> Option<(String, String)> {
    let trimmed = service.trim();
    if trimmed.is_empty() {
        return None;
    }
    if trimmed.starts_with('/') {
        let bus = sender?.trim();
        if bus.is_empty() {
            return None;
        }
        return Some((bus.to_owned(), trimmed.to_owned()));
    }
    if let Some((bus, path)) = split_canonical_key(trimmed) {
        return Some((bus.to_owned(), path.to_owned()));
    }
    Some((trimmed.to_owned(), SNI_DEFAULT_ITEM_PATH.to_owned()))
}

/// Generates a 2-letter uppercase fallback badge (e.g. `OB`, `ST`, `KP`, `SY`) from `id`/`title`.
#[must_use]
pub fn fallback_badge(id: &str, title: &str) -> String {
    let source = pick_badge_source(id, title);
    let first_word = source
        .split(|c: char| c.is_whitespace() || c == '-' || c == '_' || c == '/')
        .find(|seg| seg.chars().any(char::is_alphanumeric))
        .unwrap_or(source);

    let chars: Vec<char> = first_word.chars().filter(|c| c.is_alphanumeric()).collect();
    if chars.is_empty() {
        return "??".to_owned();
    }

    // Prefer CamelCase initials inside the first word (e.g. `KeePassXC` -> `KP`).
    let mut prev_lower = chars[0].is_lowercase();
    let mut camel_second = None;
    for &ch in &chars[1..] {
        if prev_lower && ch.is_uppercase() {
            camel_second = Some(ch);
            break;
        }
        prev_lower = ch.is_lowercase();
    }

    let mut out = String::with_capacity(2);
    push_upper_char(&mut out, chars[0]);
    if let Some(second) = camel_second {
        push_upper_char(&mut out, second);
    } else if let Some(&second) = chars.get(1) {
        push_upper_char(&mut out, second);
    } else {
        // Single-char first word: try taking first alnum char of the next word.
        let mut all_alnum = source.chars().filter(|c| c.is_alphanumeric()).skip(1);
        if let Some(second) = all_alnum.next() {
            push_upper_char(&mut out, second);
        }
    }
    out
}

fn pick_badge_source<'a>(id: &'a str, title: &'a str) -> &'a str {
    let clean_title = title.trim();
    if !clean_title.is_empty() {
        return clean_title;
    }
    let clean_id = id.trim();
    if let Some(last) = clean_id.rsplit('.').next()
        && last.chars().any(char::is_alphanumeric)
    {
        return last;
    }
    clean_id
}

fn push_upper_char(out: &mut String, ch: char) {
    for up in ch.to_uppercase() {
        if out.chars().count() < 2 {
            out.push(up);
        }
    }
}

/// Converts SNI `IconPixmap` entries (`(width, height, ARGB32 network byte order)`) into a
/// `16×16` monochrome alpha mask. Returns `None` when no valid non-empty pixmap is present.
#[must_use]
pub fn pixmaps_to_mask(pixmaps: &[(i32, i32, Vec<u8>)]) -> Option<IconMask> {
    let best = select_best_pixmap(pixmaps)?;
    let w = usize::try_from(best.0).ok()?;
    let h = usize::try_from(best.1).ok()?;
    argb32_to_mask(w, h, &best.2)
}

type SniPixmap = (i32, i32, Vec<u8>);

fn select_best_pixmap(pixmaps: &[SniPixmap]) -> Option<&SniPixmap> {
    let mut best_ge: Option<(&SniPixmap, i32)> = None;
    let mut best_lt: Option<(&SniPixmap, i32)> = None;
    let target = i32::try_from(TRAY_ICON_SIZE).unwrap_or(16);

    for entry in pixmaps {
        let (w, h, bytes) = entry;
        if *w <= 0 || *h <= 0 || *w > MAX_PIXMAP_DIM || *h > MAX_PIXMAP_DIM {
            continue;
        }
        let Ok(wu) = usize::try_from(*w) else {
            continue;
        };
        let Ok(hu) = usize::try_from(*h) else {
            continue;
        };
        let Some(expected) = wu.checked_mul(hu).and_then(|n| n.checked_mul(4)) else {
            continue;
        };
        if bytes.len() != expected {
            continue;
        }
        let side = (*w).min(*h);
        if side >= target {
            if best_ge.is_none_or(|(_, cur)| side < cur) {
                best_ge = Some((entry, side));
            }
        } else if best_lt.is_none_or(|(_, cur)| side > cur) {
            best_lt = Some((entry, side));
        }
    }

    best_ge.or(best_lt).map(|(entry, _)| entry)
}

/// Converts a single ARGB32 (big-endian `[a, r, g, b]`) buffer into a `16×16` monochrome mask.
#[must_use]
pub fn argb32_to_mask(width: usize, height: usize, argb: &[u8]) -> Option<IconMask> {
    if width == 0 || height == 0 {
        return None;
    }
    let expected = width.checked_mul(height)?.checked_mul(4)?;
    if argb.len() != expected {
        return None;
    }
    argb_to_rgba_iter_check(width, height, argb, true)
}

fn argb_to_rgba_iter_check(
    width: usize,
    height: usize,
    bytes: &[u8],
    is_argb_be: bool,
) -> Option<IconMask> {
    let pixel_at = |x: usize, y: usize| -> (u8, u8, u8, u8) {
        let off = (y * width + x) * 4;
        if is_argb_be {
            (bytes[off], bytes[off + 1], bytes[off + 2], bytes[off + 3])
        } else {
            (bytes[off + 3], bytes[off], bytes[off + 1], bytes[off + 2])
        }
    };

    let mut min_alpha = u8::MAX;
    let mut max_alpha = 0u8;
    let mut min_luma = u32::MAX;
    let mut max_luma = 0u32;
    let mut edge_luma_sum = 0u64;
    let mut edge_count = 0u64;
    let mut opaque_luma_sum = 0u64;
    let mut opaque_count = 0u64;

    for y in 0..height {
        for x in 0..width {
            let (a, r, g, b) = pixel_at(x, y);
            min_alpha = min_alpha.min(a);
            max_alpha = max_alpha.max(a);
            if a >= 128 {
                let l = luma_u32(r, g, b);
                min_luma = min_luma.min(l);
                max_luma = max_luma.max(l);
                opaque_luma_sum += u64::from(l);
                opaque_count += 1;
                let on_border = x == 0
                    || y == 0
                    || x + 1 == width
                    || y + 1 == height
                    || pixel_at(x - 1, y).0 < 128
                    || pixel_at(x + 1, y).0 < 128
                    || pixel_at(x, y - 1).0 < 128
                    || pixel_at(x, y + 1).0 < 128;
                if on_border {
                    edge_luma_sum += u64::from(l);
                    edge_count += 1;
                }
            }
        }
    }
    if max_alpha == 0 {
        return None;
    }

    // Extract inner symbol by luminance when the icon has an opaque canvas or a colored badge
    // with transparent corners (e.g. Telegram, Vesktop, Blueman). Flat symbolic icons stay alpha.
    let luma_range = if opaque_count > 0 {
        max_luma.saturating_sub(min_luma)
    } else {
        0
    };
    let use_luma = min_alpha >= 250 || luma_range >= 64;
    let (bg_luma, bright_fg, span) = if use_luma {
        let bg = if min_alpha >= 250 {
            let corners = [
                pixel_at(0, 0),
                pixel_at(width - 1, 0),
                pixel_at(0, height - 1),
                pixel_at(width - 1, height - 1),
            ];
            corners
                .iter()
                .map(|&(_, r, g, b)| luma_u32(r, g, b))
                .sum::<u32>()
                / 4
        } else if let Some(avg) = edge_luma_sum.checked_div(edge_count) {
            u32::try_from(avg).unwrap_or(128)
        } else {
            opaque_luma_sum
                .checked_div(opaque_count)
                .and_then(|v| u32::try_from(v).ok())
                .unwrap_or(128)
        };
        let hi = max_luma.saturating_sub(bg);
        let lo = bg.saturating_sub(min_luma);
        if hi >= lo {
            (bg, true, hi.max(1))
        } else {
            (bg, false, lo.max(1))
        }
    } else {
        (0, true, 1)
    };

    let mut alpha = [0u8; TRAY_ICON_SIZE * TRAY_ICON_SIZE];
    let mut any_non_zero = false;

    for dy in 0..TRAY_ICON_SIZE {
        let y0 = (dy * height) / TRAY_ICON_SIZE;
        let y1 = (((dy + 1) * height) / TRAY_ICON_SIZE)
            .max(y0 + 1)
            .min(height);
        for dx in 0..TRAY_ICON_SIZE {
            let x0 = (dx * width) / TRAY_ICON_SIZE;
            let x1 = (((dx + 1) * width) / TRAY_ICON_SIZE).max(x0 + 1).min(width);

            let mut sum = 0u64;
            let mut count = 0u64;
            for sy in y0..y1 {
                for sx in x0..x1 {
                    let (a, r, g, b) = pixel_at(sx, sy);
                    let val = if use_luma {
                        if a < 32 {
                            0
                        } else {
                            let l = luma_u32(r, g, b);
                            let dist = if bright_fg {
                                l.saturating_sub(bg_luma)
                            } else {
                                bg_luma.saturating_sub(l)
                            };
                            let norm = (dist * 255 / span).min(255);
                            (norm * u32::from(a)) / 255
                        }
                    } else {
                        u32::from(a)
                    };
                    sum += u64::from(val);
                    count += 1;
                }
            }
            let avg = sum
                .checked_div(count)
                .map_or(0, |v| u8::try_from(v.min(255)).unwrap_or(255));
            if avg > 0 {
                any_non_zero = true;
            }
            alpha[dy * TRAY_ICON_SIZE + dx] = avg;
        }
    }

    any_non_zero.then_some(IconMask { alpha })
}

const fn luma_u32(r: u8, g: u8, b: u8) -> u32 {
    (299 * r as u32 + 587 * g as u32 + 114 * b as u32) / 1000
}

/// Computes a lightweight FNV-1a 64-bit hash over an SNI `IconPixmap` slice for cache keying.
#[must_use]
pub fn hash_pixmaps(pixmaps: &[(i32, i32, Vec<u8>)]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for (w, h_px, bytes) in pixmaps {
        for b in w.to_le_bytes().into_iter().chain(h_px.to_le_bytes()) {
            h ^= u64::from(b);
            h = h.wrapping_mul(0x0100_0000_01b3);
        }
        // Mix length + sampled bytes to stay fast even on 256×256 pixmaps.
        for b in (bytes.len() as u64).to_le_bytes() {
            h ^= u64::from(b);
            h = h.wrapping_mul(0x0100_0000_01b3);
        }
        let step = (bytes.len() / 256).max(1);
        let mut idx = 0;
        while idx < bytes.len() {
            h ^= u64::from(bytes[idx]);
            h = h.wrapping_mul(0x0100_0000_01b3);
            idx += step;
        }
    }
    h
}

/// Bounded local lookup for an SNI `IconName` (absolute raster file or standard hicolor/pixmaps).
#[must_use]
pub fn load_icon_by_name(icon_name: &str) -> Option<IconMask> {
    let trimmed = icon_name.trim();
    if trimmed.is_empty() || trimmed.contains('\0') {
        return None;
    }

    let as_path = Path::new(trimmed);
    if as_path.is_absolute() {
        return load_icon_from_file(as_path);
    }

    // Reject path traversal in themed icon names.
    if trimmed.contains('/') || trimmed.contains("..") {
        return None;
    }

    for candidate in candidate_icon_paths(trimmed) {
        if let Some(mask) = load_icon_from_file(&candidate) {
            return Some(mask);
        }
    }
    None
}

fn candidate_icon_paths(icon_name: &str) -> Vec<PathBuf> {
    let mut roots = Vec::new();
    if let Ok(xdg_data) = std::env::var("XDG_DATA_HOME")
        && !xdg_data.trim().is_empty()
    {
        roots.push(PathBuf::from(xdg_data).join("icons/hicolor"));
    } else if let Ok(home) = std::env::var("HOME")
        && !home.trim().is_empty()
    {
        roots.push(PathBuf::from(home).join(".local/share/icons/hicolor"));
    }
    roots.push(PathBuf::from("/usr/share/icons/hicolor"));

    let mut out = Vec::new();
    for root in roots {
        for size in ["16x16", "22x22", "24x24", "32x32", "48x48"] {
            for category in ["status", "apps", "panel"] {
                out.push(
                    root.join(size)
                        .join(category)
                        .join(format!("{icon_name}.png")),
                );
            }
        }
    }
    out.push(PathBuf::from("/usr/share/pixmaps").join(format!("{icon_name}.png")));
    out
}

fn load_icon_from_file(path: &Path) -> Option<IconMask> {
    let meta = fs::metadata(path).ok()?;
    if !meta.is_file() || meta.len() == 0 || meta.len() > MAX_ICON_FILE_BYTES {
        return None;
    }
    let decoded = image::open(path).ok()?;
    let rgba = decoded.to_rgba8();
    let w = usize::try_from(rgba.width()).ok()?;
    let h = usize::try_from(rgba.height()).ok()?;
    argb_to_rgba_iter_check(w, h, rgba.as_raw(), false)
}
