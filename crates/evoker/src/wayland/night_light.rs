//! Native Wayland night-light / warm color-temperature filter via `zwlr_gamma_control_manager_v1`.
//!
//! Zero external binaries (`wlsunset` not required), zero background threads, and zero idle timers:
//! per-output `zwlr_gamma_control_v1` handles are acquired only while night light is enabled and
//! destroyed immediately when disabled (restoring the compositor's original gamma table and
//! releasing exclusive control).

use std::ffi::CStr;
use std::fs::File;
use std::io::{self, Seek as _, SeekFrom, Write as _};
use std::os::fd::{AsFd as _, FromRawFd as _, OwnedFd};

use evoker_core::config::{NIGHT_LIGHT_TEMP_MAX_K, NIGHT_LIGHT_TEMP_MIN_K};
use smithay_client_toolkit::reexports::protocols_wlr::gamma_control::v1::client::{
    zwlr_gamma_control_manager_v1::{self, ZwlrGammaControlManagerV1},
    zwlr_gamma_control_v1::{self, ZwlrGammaControlV1},
};

use super::*;

/// Maximum accepted gamma ramp size per channel (modern Intel/Xe DRM multi-segment LUTs
/// report `262_145` entries; `1_048_576` caps memory safely while supporting all hardware LUTs).
const MAX_GAMMA_RAMP_SIZE: usize = 1_048_576;

/// Neutral D65 daylight reference temperature (Kelvin) used to normalize warm multipliers.
const DAYLIGHT_NEUTRAL_K: f64 = 6500.0;

/// Active per-output gamma control handle owned by [`WaylandState`].
pub(super) struct NightLightOutputControl {
    pub(super) control: ZwlrGammaControlV1,
    pub(super) gamma_size: Option<usize>,
}

/// Computes normalized `(R, G, B)` channel multipliers (`0.0..=1.0`) for a Kelvin color
/// temperature (`2500..=6000`), normalized against `6500 K` D65 daylight.
#[must_use]
pub fn kelvin_to_rgb_multipliers(kelvin: u16) -> (f64, f64, f64) {
    let clamped = kelvin.clamp(NIGHT_LIGHT_TEMP_MIN_K, NIGHT_LIGHT_TEMP_MAX_K);
    let (r_raw, g_raw, b_raw) = raw_planckian_rgb(f64::from(clamped));
    let (r_ref, g_ref, b_ref) = raw_planckian_rgb(DAYLIGHT_NEUTRAL_K);
    (
        (r_raw / r_ref).clamp(0.0, 1.0),
        (g_raw / g_ref).clamp(0.0, 1.0),
        (b_raw / b_ref).clamp(0.0, 1.0),
    )
}

fn raw_planckian_rgb(kelvin: f64) -> (f64, f64, f64) {
    let temp = (kelvin / 100.0).clamp(10.0, 400.0);
    let r = 1.0;
    let g = ((99.470_802_586_1 * temp.ln() - 161.119_568_166_1) / 255.0).clamp(0.0, 1.0);
    let b = if temp <= 19.0 {
        0.0
    } else {
        ((138.517_731_223_1 * (temp - 10.0).ln() - 305.044_792_730_7) / 255.0).clamp(0.0, 1.0)
    };
    (r, g, b)
}

/// Builds the 3 successive native-endian `u16` gamma ramps (`R`, `G`, `B`) expected by
/// `zwlr_gamma_control_v1.set_gamma`.
#[must_use]
pub fn build_gamma_ramps(size: usize, kelvin: u16) -> Vec<u8> {
    if size == 0 {
        return Vec::new();
    }
    let (r_scale, g_scale, b_scale) = kelvin_to_rgb_multipliers(kelvin);
    let mut out = Vec::with_capacity(size.saturating_mul(3).saturating_mul(2));
    for scale in [r_scale, g_scale, b_scale] {
        for idx in 0..size {
            let norm = if size <= 1 {
                1.0
            } else {
                (idx as f64) / ((size - 1) as f64)
            };
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let val = (norm * scale * f64::from(u16::MAX))
                .round()
                .clamp(0.0, f64::from(u16::MAX)) as u16;
            out.extend_from_slice(&val.to_ne_bytes());
        }
    }
    out
}

fn create_gamma_fd(bytes: &[u8]) -> io::Result<OwnedFd> {
    let mut file = create_anonymous_file()?;
    file.write_all(bytes)?;
    file.seek(SeekFrom::Start(0))?;
    Ok(file.into())
}

fn create_anonymous_file() -> io::Result<File> {
    const NAME: &CStr = c"evoker-gamma";
    // SAFETY: `memfd_create` takes a valid NUL-terminated C string and `MFD_CLOEXEC`.
    let raw_fd = unsafe { libc::memfd_create(NAME.as_ptr(), libc::MFD_CLOEXEC) };
    if raw_fd >= 0 {
        // SAFETY: `raw_fd` is a newly created valid file descriptor owned exclusively by us.
        return Ok(unsafe { File::from_raw_fd(raw_fd) });
    }

    // Fallback: unlinked unique 0600 file (`O_EXCL | O_NOFOLLOW`) if the kernel rejects `memfd_create`.
    static GAMMA_TMP_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    for _ in 0..8 {
        let seq = GAMMA_TMP_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let path =
            std::env::temp_dir().join(format!("evoker-gamma-{}-{seq}.tmp", std::process::id(),));
        let mut opts = std::fs::OpenOptions::new();
        opts.read(true).write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt as _;
            opts.mode(0o600).custom_flags(libc::O_NOFOLLOW);
        }
        match opts.open(&path) {
            Ok(file) => {
                let _ = std::fs::remove_file(&path);
                return Ok(file);
            }
            Err(err) if err.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(err) => return Err(err),
        }
    }
    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "unable to allocate unique temporary gamma file",
    ))
}

impl WaylandState {
    pub(super) fn night_light_supported(&self) -> bool {
        self.gamma_control_manager.is_some()
    }

    pub(super) fn sync_night_light_outputs(&mut self) {
        if !self.config.night_light.enabled {
            self.destroy_all_night_light_controls();
            return;
        }
        let Some(ref manager) = self.gamma_control_manager else {
            return;
        };
        let temp = self.config.night_light.temperature;

        // Re-apply temperature on outputs that already reported their gamma ramp size.
        for entry in self.night_light_controls.values() {
            if let Some(size) = entry.gamma_size {
                apply_gamma_to_control(&entry.control, size, temp);
            }
        }

        // Acquire gamma controls for any tracked outputs that don't have one yet.
        let pending: Vec<(u64, wl_output::WlOutput)> = self
            .wl_outputs
            .iter()
            .filter(|(id, _)| !self.night_light_controls.contains_key(id))
            .map(|(&id, out)| (id, out.clone()))
            .collect();
        for (output_id, output) in pending {
            let control = manager.get_gamma_control(&output, &self.qh, output_id);
            self.night_light_controls.insert(
                output_id,
                NightLightOutputControl {
                    control,
                    gamma_size: None,
                },
            );
        }
    }

    pub(super) fn register_night_light_for_output(
        &mut self,
        output_id: u64,
        output: &wl_output::WlOutput,
    ) {
        if !self.config.night_light.enabled || self.night_light_controls.contains_key(&output_id) {
            return;
        }
        let Some(ref manager) = self.gamma_control_manager else {
            return;
        };
        let control = manager.get_gamma_control(output, &self.qh, output_id);
        self.night_light_controls.insert(
            output_id,
            NightLightOutputControl {
                control,
                gamma_size: None,
            },
        );
    }

    pub(super) fn remove_night_light_for_output(&mut self, output_id: u64) {
        if let Some(entry) = self.night_light_controls.remove(&output_id) {
            entry.control.destroy();
        }
    }

    pub(super) fn destroy_all_night_light_controls(&mut self) {
        for (_, entry) in self.night_light_controls.drain() {
            entry.control.destroy();
        }
    }

    pub(super) fn set_night_light(
        &mut self,
        enabled: bool,
        temperature: u16,
        stderr: &mut dyn io::Write,
    ) -> IpcResponse {
        let clamped_temp = temperature.clamp(NIGHT_LIGHT_TEMP_MIN_K, NIGHT_LIGHT_TEMP_MAX_K);
        if enabled && !self.night_light_supported() {
            return IpcResponse::error(
                "el compositor Wayland no soporta zwlr_gamma_control_manager_v1",
            );
        }
        self.config.night_light.enabled = enabled;
        self.config.night_light.temperature = clamped_temp;
        self.night_light_enabled_override = Some(enabled);
        self.night_light_temp_override = Some(clamped_temp);
        self.save_shell_state(None, stderr);
        self.sync_night_light_outputs();
        self.sync_quick_panel();
        IpcResponse::night_light(enabled, clamped_temp)
    }

    pub(super) fn handle_night_light_ipc(
        &mut self,
        action: NightLightAction,
        stderr: &mut dyn io::Write,
    ) -> IpcResponse {
        let cur_enabled = self.config.night_light.enabled;
        let cur_temp = self.config.night_light.temperature;
        match action {
            NightLightAction::Status => IpcResponse::night_light(cur_enabled, cur_temp),
            NightLightAction::On => self.set_night_light(true, cur_temp, stderr),
            NightLightAction::Off => self.set_night_light(false, cur_temp, stderr),
            NightLightAction::Toggle => self.set_night_light(!cur_enabled, cur_temp, stderr),
            NightLightAction::SetTemp { kelvin } => self.set_night_light(true, kelvin, stderr),
        }
    }
}

fn apply_gamma_to_control(control: &ZwlrGammaControlV1, size: usize, kelvin: u16) {
    let bytes = build_gamma_ramps(size, kelvin);
    if bytes.is_empty() {
        return;
    }
    if let Ok(fd) = create_gamma_fd(&bytes) {
        control.set_gamma(fd.as_fd());
    }
}

impl Dispatch<ZwlrGammaControlManagerV1, ()> for WaylandState {
    fn event(
        _state: &mut Self,
        _proxy: &ZwlrGammaControlManagerV1,
        _event: zwlr_gamma_control_manager_v1::Event,
        _data: &(),
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<ZwlrGammaControlV1, u64> for WaylandState {
    fn event(
        state: &mut Self,
        proxy: &ZwlrGammaControlV1,
        event: zwlr_gamma_control_v1::Event,
        output_id: &u64,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
    ) {
        match event {
            zwlr_gamma_control_v1::Event::GammaSize { size } => {
                let ramp_len = usize::try_from(size).unwrap_or(0);
                if ramp_len == 0 || ramp_len > MAX_GAMMA_RAMP_SIZE {
                    let _ = writeln!(
                        io::stderr(),
                        "{}: warning: unsupported gamma_size {size} on output {output_id}",
                        evoker_core::APP_ID
                    );
                    state.remove_night_light_for_output(*output_id);
                    return;
                }
                if let Some(entry) = state.night_light_controls.get_mut(output_id) {
                    entry.gamma_size = Some(ramp_len);
                    if state.config.night_light.enabled {
                        apply_gamma_to_control(
                            proxy,
                            ramp_len,
                            state.config.night_light.temperature,
                        );
                    }
                }
            }
            zwlr_gamma_control_v1::Event::Failed => {
                let _ = writeln!(
                    io::stderr(),
                    "{}: warning: zwlr_gamma_control_v1 failed on output {output_id}",
                    evoker_core::APP_ID
                );
                state.remove_night_light_for_output(*output_id);
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use std::io::Read as _;

    use super::*;

    #[test]
    fn kelvin_multipliers_get_progressively_warmer_at_lower_kelvin() {
        let (r60, g60, b60) = kelvin_to_rgb_multipliers(6000);
        assert!((r60 - 1.0).abs() < 1e-9);
        assert!(g60 < 1.0 && g60 > 0.90);
        assert!(b60 < g60 && b60 > 0.85);

        let (r40, g40, b40) = kelvin_to_rgb_multipliers(4000);
        assert!((r40 - 1.0).abs() < 1e-9);
        assert!(g40 < g60 && g40 > 0.70);
        assert!(b40 < g40 && b40 < b60);

        let (r25, g25, b25) = kelvin_to_rgb_multipliers(2500);
        assert!((r25 - 1.0).abs() < 1e-9);
        assert!(g25 < g40);
        assert!(b25 < b40 && b25 > 0.20);
    }

    #[test]
    fn build_gamma_ramps_produces_valid_rgb_u16_tables() {
        let warm = build_gamma_ramps(256, 3500);
        assert_eq!(warm.len(), 256 * 3 * 2);
        let warm_vals: Vec<u16> = warm
            .as_chunks::<2>()
            .0
            .iter()
            .map(|&c| u16::from_ne_bytes(c))
            .collect();
        assert_eq!(warm_vals[0], 0);
        assert_eq!(warm_vals[256], 0);
        assert_eq!(warm_vals[512], 0);
        let r_max = warm_vals[255];
        let g_max = warm_vals[511];
        let b_max = warm_vals[767];
        assert_eq!(r_max, u16::MAX);
        assert!(g_max < r_max);
        assert!(b_max < g_max);

        // Verify modern Intel/Xe multi-segment LUT size (262_145) is within the safety cap.
        const { assert!(262_145 <= MAX_GAMMA_RAMP_SIZE) };
    }

    #[test]
    fn create_gamma_fd_roundtrips_bytes_from_offset_zero() -> io::Result<()> {
        let payload = build_gamma_ramps(16, 4000);
        let fd = create_gamma_fd(&payload)?;
        let mut file = File::from(fd);
        let mut read_back = Vec::new();
        file.read_to_end(&mut read_back)?;
        assert_eq!(read_back, payload);
        Ok(())
    }
}
