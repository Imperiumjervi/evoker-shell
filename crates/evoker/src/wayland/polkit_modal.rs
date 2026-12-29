//! Ephemeral centered `layer-shell` TUI modal for `evoker polkit-agent`.

use std::env;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::thread;

use calloop::EventLoop;
use calloop::channel::{self, Event as ChannelEvent, Sender};
use evoker_core::config::{Config, EvokerPaths, XdgEnv};
use evoker_core::palette::Palette;
use smithay_client_toolkit::{
    compositor::{CompositorHandler, CompositorState},
    delegate_registry,
    output::{OutputHandler, OutputState},
    reexports::client::{
        Connection, QueueHandle,
        globals::registry_queue_init,
        protocol::{wl_keyboard, wl_output, wl_pointer, wl_seat, wl_surface},
    },
    registry::{ProvidesRegistryState, RegistryState},
    registry_handlers,
    seat::{
        Capability, SeatHandler, SeatState,
        keyboard::{KeyEvent, KeyboardHandler, Keysym, Modifiers, RawModifiers},
        pointer::{BTN_LEFT, PointerEvent, PointerEventKind, PointerHandler},
    },
    shell::{
        WaylandSurface,
        wlr_layer::{
            Anchor, KeyboardInteractivity, Layer, LayerShell, LayerShellHandler, LayerSurface,
            LayerSurfaceConfigure,
        },
    },
    shm::{Shm, ShmHandler},
};

use crate::modules::polkit::{
    POLKIT_MODAL_HEIGHT, POLKIT_MODAL_WIDTH, PolkitAction, PolkitDialogState, PolkitLayout,
    PolkitRequest, draw_polkit_modal,
    helper::{HelperOutcome, authenticate_via_helper},
};
use crate::render::{TextEngine, new_opaque_pixmap};
use crate::wayland::output::ScaleFactor;
use crate::wayland::shm::ShmCanvas;

pub(super) enum ModalEvent {
    ExternalCancel,
    HelperDone(HelperOutcome),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ModalOutcome {
    Authenticated,
    Cancelled,
}

fn load_runtime_theme() -> (Config, Palette) {
    let get_path = |k: &str| env::var_os(k).filter(|v| !v.is_empty()).map(PathBuf::from);
    let home = get_path("HOME");
    let config_home = get_path("XDG_CONFIG_HOME");
    let cache_home = get_path("XDG_CACHE_HOME");
    let data_home = get_path("XDG_DATA_HOME");
    let state_home = get_path("XDG_STATE_HOME");
    let runtime_dir = get_path("XDG_RUNTIME_DIR");
    let paths = EvokerPaths::resolve(&XdgEnv {
        home: home.as_deref(),
        config_home: config_home.as_deref(),
        cache_home: cache_home.as_deref(),
        data_home: data_home.as_deref(),
        state_home: state_home.as_deref(),
        runtime_dir: runtime_dir.as_deref(),
    })
    .ok();

    let cfg = paths
        .as_ref()
        .map(EvokerPaths::config_file)
        .filter(|p| p.is_file())
        .and_then(|p| Config::from_file(&p).ok())
        .unwrap_or_default();
    let _ = evoker_core::i18n::set_language(cfg.general.language);

    let palette = paths
        .as_ref()
        .map(|p| p.cache_dir.join("palette.json"))
        .and_then(|p| fs::read_to_string(p).ok())
        .and_then(|raw| serde_json::from_str::<Palette>(&raw).ok())
        .unwrap_or(cfg.palette.fixed);

    (cfg, palette)
}

struct ModalApp {
    registry_state: RegistryState,
    output_state: OutputState,
    seat_state: SeatState,
    shm: Shm,
    layer: LayerSurface,
    canvas: ShmCanvas,
    text_engine: TextEngine,
    config: Config,
    palette: Palette,
    dialog: PolkitDialogState,
    layout: PolkitLayout,
    ev_tx: Sender<ModalEvent>,
    configured: bool,
    dirty: bool,
    width: u32,
    height: u32,
    outcome: Option<ModalOutcome>,
}

impl ModalApp {
    fn submit_password(&mut self) {
        let user = self.dialog.request.identity_user.clone();
        let cookie = self.dialog.request.cookie.clone();
        let mut pw_buf = self.dialog.password_bytes().to_vec();
        let tx = self.ev_tx.clone();
        self.dirty = true;
        let spawned = thread::Builder::new()
            .name("evoker-polkit-helper".to_owned())
            .spawn(move || {
                let res = authenticate_via_helper(&user, &cookie, &pw_buf);
                // SAFETY: zeroize temporary password copy immediately after helper consumes it.
                #[allow(unsafe_code)]
                unsafe {
                    for b in &mut pw_buf {
                        std::ptr::write_volatile(b, 0);
                    }
                }
                pw_buf.clear();
                let _ = tx.send(ModalEvent::HelperDone(res));
            });
        if spawned.is_err() {
            self.dialog.authenticating = false;
            self.dialog.set_error(
                evoker_core::i18n::tr(evoker_core::i18n::TextKey::PolkitAuthFailed).to_owned(),
            );
        }
    }

    fn apply_action(&mut self, action: PolkitAction) {
        match action {
            PolkitAction::None => {}
            PolkitAction::Redraw => self.dirty = true,
            PolkitAction::Submit => self.submit_password(),
            PolkitAction::Cancel => self.outcome = Some(ModalOutcome::Cancelled),
        }
    }

    fn redraw_if_dirty(&mut self) {
        if !self.configured || !self.dirty {
            return;
        }
        let Ok(mut pm) = new_opaque_pixmap(self.width, self.height, self.palette.bg) else {
            return;
        };
        self.layout = draw_polkit_modal(
            &mut pm,
            &mut self.text_engine,
            &self.dialog,
            &self.palette,
            ScaleFactor::default(),
            &self.config.tui,
        );
        if self
            .canvas
            .paint_pixmap(self.layer.wl_surface(), &pm)
            .is_ok()
        {
            self.dirty = false;
        }
    }
}

pub(super) fn run_polkit_modal(
    req: PolkitRequest,
    ev_tx: Sender<ModalEvent>,
    ev_rx: channel::Channel<ModalEvent>,
) -> ModalOutcome {
    let (config, palette) = load_runtime_theme();
    let mut sink = io::sink();
    let Ok(text_engine) = TextEngine::load(
        Path::new(&config.general.font_primary),
        f32::from(config.general.font_size),
        &mut sink,
    ) else {
        return ModalOutcome::Cancelled;
    };
    let Ok(conn) = Connection::connect_to_env() else {
        return ModalOutcome::Cancelled;
    };
    let Ok((globals, event_queue)) = registry_queue_init::<ModalApp>(&conn) else {
        return ModalOutcome::Cancelled;
    };
    let qh = event_queue.handle();
    let Ok(compositor) = CompositorState::bind(&globals, &qh) else {
        return ModalOutcome::Cancelled;
    };
    let Ok(shm) = Shm::bind(&globals, &qh) else {
        return ModalOutcome::Cancelled;
    };
    let Ok(layer_shell) = LayerShell::bind(&globals, &qh) else {
        return ModalOutcome::Cancelled;
    };
    let Ok(canvas) = ShmCanvas::new(&shm) else {
        return ModalOutcome::Cancelled;
    };
    let surface = compositor.create_surface(&qh);
    let layer = layer_shell.create_layer_surface(
        &qh,
        surface,
        Layer::Overlay,
        Some(evoker_core::namespace("polkit")),
        None,
    );
    layer.set_anchor(Anchor::empty());
    layer.set_size(POLKIT_MODAL_WIDTH, POLKIT_MODAL_HEIGHT);
    layer.set_exclusive_zone(-1);
    layer.set_keyboard_interactivity(KeyboardInteractivity::Exclusive);
    layer.commit();

    let mut state = ModalApp {
        registry_state: RegistryState::new(&globals),
        output_state: OutputState::new(&globals, &qh),
        seat_state: SeatState::new(&globals, &qh),
        shm,
        layer,
        canvas,
        text_engine,
        config,
        palette,
        dialog: PolkitDialogState::new(req),
        layout: PolkitLayout::default(),
        ev_tx,
        configured: false,
        dirty: true,
        width: POLKIT_MODAL_WIDTH,
        height: POLKIT_MODAL_HEIGHT,
        outcome: None,
    };

    let Ok(mut ev_loop) = EventLoop::<ModalApp>::try_new() else {
        return ModalOutcome::Cancelled;
    };
    let handle = ev_loop.handle();
    let wl_source = smithay_client_toolkit::reexports::calloop_wayland_source::WaylandSource::new(
        conn,
        event_queue,
    );
    if wl_source.insert(handle.clone()).is_err() {
        return ModalOutcome::Cancelled;
    }
    if handle
        .insert_source(ev_rx, |ev, (), app: &mut ModalApp| {
            if let ChannelEvent::Msg(msg) = ev {
                match msg {
                    ModalEvent::ExternalCancel => {
                        app.dialog.cancel();
                        app.outcome = Some(ModalOutcome::Cancelled);
                    }
                    ModalEvent::HelperDone(HelperOutcome::Success) => {
                        app.dialog.clear_password();
                        app.outcome = Some(ModalOutcome::Authenticated);
                    }
                    ModalEvent::HelperDone(HelperOutcome::Failure(err)) => {
                        app.dialog.set_error(err);
                        app.dirty = true;
                    }
                }
            }
        })
        .is_err()
    {
        return ModalOutcome::Cancelled;
    }

    while state.outcome.is_none() {
        state.redraw_if_dirty();
        if ev_loop.dispatch(None, &mut state).is_err() {
            break;
        }
    }
    state.dialog.clear_password();
    state.outcome.unwrap_or(ModalOutcome::Cancelled)
}

impl CompositorHandler for ModalApp {
    fn scale_factor_changed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: i32,
    ) {
    }
    fn transform_changed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: wl_output::Transform,
    ) {
    }
    fn frame(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_surface::WlSurface, _: u32) {}
    fn surface_enter(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: &wl_output::WlOutput,
    ) {
    }
    fn surface_leave(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: &wl_output::WlOutput,
    ) {
    }
}

impl OutputHandler for ModalApp {
    fn output_state(&mut self) -> &mut OutputState {
        &mut self.output_state
    }
    fn new_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
    fn update_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
    fn output_destroyed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
}

impl LayerShellHandler for ModalApp {
    fn closed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &LayerSurface) {
        self.dialog.cancel();
        self.outcome = Some(ModalOutcome::Cancelled);
    }

    fn configure(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &LayerSurface,
        configure: LayerSurfaceConfigure,
        _: u32,
    ) {
        if configure.new_size.0 > 0 {
            self.width = configure.new_size.0;
        }
        if configure.new_size.1 > 0 {
            self.height = configure.new_size.1;
        }
        self.configured = true;
        self.dirty = true;
        self.redraw_if_dirty();
    }
}

impl SeatHandler for ModalApp {
    fn seat_state(&mut self) -> &mut SeatState {
        &mut self.seat_state
    }
    fn new_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat) {}
    fn new_capability(
        &mut self,
        _: &Connection,
        qh: &QueueHandle<Self>,
        seat: wl_seat::WlSeat,
        capability: Capability,
    ) {
        if capability == Capability::Keyboard {
            let _ = self.seat_state.get_keyboard(qh, &seat, None);
        } else if capability == Capability::Pointer {
            let _ = self.seat_state.get_pointer(qh, &seat);
        }
    }
    fn remove_capability(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: wl_seat::WlSeat,
        _: Capability,
    ) {
    }
    fn remove_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat) {}
}

impl KeyboardHandler for ModalApp {
    fn enter(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: &wl_surface::WlSurface,
        _: u32,
        _: &[u32],
        _: &[Keysym],
    ) {
    }
    fn leave(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: &wl_surface::WlSurface,
        _: u32,
    ) {
    }
    fn release_key(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: u32,
        _: KeyEvent,
    ) {
    }
    fn update_modifiers(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: u32,
        _: Modifiers,
        _: RawModifiers,
        _: u32,
    ) {
    }
    fn repeat_key(
        &mut self,
        conn: &Connection,
        qh: &QueueHandle<Self>,
        kb: &wl_keyboard::WlKeyboard,
        serial: u32,
        event: KeyEvent,
    ) {
        self.press_key(conn, qh, kb, serial, event);
    }

    fn press_key(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: u32,
        event: KeyEvent,
    ) {
        let action = match event.keysym {
            Keysym::Escape => self.dialog.cancel(),
            Keysym::Return | Keysym::KP_Enter => self.dialog.activate(),
            Keysym::BackSpace => {
                if self.dialog.backspace() {
                    PolkitAction::Redraw
                } else {
                    PolkitAction::None
                }
            }
            Keysym::Tab | Keysym::Right | Keysym::Down => {
                if self.dialog.cycle_focus(1) {
                    PolkitAction::Redraw
                } else {
                    PolkitAction::None
                }
            }
            Keysym::ISO_Left_Tab | Keysym::Left | Keysym::Up => {
                if self.dialog.cycle_focus(-1) {
                    PolkitAction::Redraw
                } else {
                    PolkitAction::None
                }
            }
            _ => {
                let mut changed = false;
                if let Some(ref utf8) = event.utf8 {
                    for ch in utf8.chars() {
                        if self.dialog.push_char(ch) {
                            changed = true;
                        }
                    }
                }
                if changed {
                    PolkitAction::Redraw
                } else {
                    PolkitAction::None
                }
            }
        };
        self.apply_action(action);
    }
}

impl PointerHandler for ModalApp {
    fn pointer_frame(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_pointer::WlPointer,
        events: &[PointerEvent],
    ) {
        for ev in events {
            #[allow(clippy::cast_possible_truncation)]
            let (px, py) = (ev.position.0.round() as i32, ev.position.1.round() as i32);
            match ev.kind {
                PointerEventKind::Motion { .. } | PointerEventKind::Enter { .. } => {
                    if self.dialog.set_hovered(self.layout.hit_test(px, py)) {
                        self.dirty = true;
                    }
                }
                PointerEventKind::Leave { .. } => {
                    if self.dialog.set_hovered(None) {
                        self.dirty = true;
                    }
                }
                PointerEventKind::Press {
                    button: BTN_LEFT, ..
                } => {
                    if let Some(target) = self.layout.hit_test(px, py) {
                        let action = self.dialog.click(target);
                        self.apply_action(action);
                    }
                }
                _ => {}
            }
        }
    }
}

impl ShmHandler for ModalApp {
    fn shm_state(&mut self) -> &mut Shm {
        &mut self.shm
    }
}

impl ProvidesRegistryState for ModalApp {
    fn registry(&mut self) -> &mut RegistryState {
        &mut self.registry_state
    }
    registry_handlers![OutputState, SeatState];
}

delegate_registry!(ModalApp);
smithay_client_toolkit::delegate_dispatch2!(ModalApp);
