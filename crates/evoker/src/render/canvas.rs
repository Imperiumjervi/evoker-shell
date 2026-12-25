//! Lightweight native-`BGRA` 2D pixel buffer (`Pixmap`) replacing `tiny-skia`
//! (zero path rasterizer bloat, zero `unsafe`, direct `wl_shm` `BGRA` byte layout).

/// Premultiplied pixel stored directly in Wayland `wl_shm` `BGRA` order (`[b, g, r, a]`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(transparent)]
pub struct PremultipliedColorU8([u8; 4]);

impl PremultipliedColorU8 {
    /// Constructs a premultiplied pixel from `(r, g, b, a)`, returning `None` if any channel exceeds `a`.
    #[must_use]
    pub const fn from_rgba(r: u8, g: u8, b: u8, a: u8) -> Option<Self> {
        if r <= a && g <= a && b <= a {
            Some(Self([b, g, r, a]))
        } else {
            None
        }
    }

    #[must_use]
    pub const fn red(self) -> u8 {
        self.0[2]
    }

    #[must_use]
    pub const fn green(self) -> u8 {
        self.0[1]
    }

    #[must_use]
    pub const fn blue(self) -> u8 {
        self.0[0]
    }

    #[cfg(test)]
    #[must_use]
    pub const fn alpha(self) -> u8 {
        self.0[3]
    }
}

/// Owned 2D software surface storing `width × height` native-`BGRA` [`PremultipliedColorU8`] pixels.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pixmap {
    width: u32,
    height: u32,
    pixels: Vec<PremultipliedColorU8>,
}

impl Pixmap {
    /// Allocates a zero-initialized `width × height` pixmap (`None` on zero dimensions or overflow).
    #[must_use]
    pub fn new(width: u32, height: u32) -> Option<Self> {
        if width == 0 || height == 0 {
            return None;
        }
        let count = usize::try_from(width)
            .ok()?
            .checked_mul(usize::try_from(height).ok()?)?;
        let _byte_len = count.checked_mul(4)?;
        let mut pixels = Vec::new();
        pixels.try_reserve_exact(count).ok()?;
        pixels.resize(count, PremultipliedColorU8([0, 0, 0, 0]));
        Some(Self {
            width,
            height,
            pixels,
        })
    }

    #[must_use]
    pub const fn width(&self) -> u32 {
        self.width
    }

    #[must_use]
    pub const fn height(&self) -> u32 {
        self.height
    }

    #[must_use]
    pub fn pixels(&self) -> &[PremultipliedColorU8] {
        &self.pixels
    }

    #[must_use]
    pub fn pixels_mut(&mut self) -> &mut [PremultipliedColorU8] {
        &mut self.pixels
    }

    /// Raw packed `BGRA` byte view of this surface (`width * height * 4` bytes).
    #[must_use]
    pub fn data(&self) -> &[u8] {
        // SAFETY: `PremultipliedColorU8` is `#[repr(transparent)]` over `[u8; 4]` (align 1, no padding).
        #[allow(unsafe_code)]
        unsafe {
            std::slice::from_raw_parts(
                self.pixels.as_ptr().cast::<u8>(),
                self.pixels.len().saturating_mul(4),
            )
        }
    }
}
