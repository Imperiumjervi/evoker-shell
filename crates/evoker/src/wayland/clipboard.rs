//! Native Wayland clipboard (`wl_data_device`) without external helpers (`wl-copy`).
//!
//! Keeps the active `CopyPasteSource` alive inside `ClipboardState` after `evoker:launcher`
//! closes so paste requests continue to be served until the compositor sends `cancelled`,
//! another selection replaces it, or the daemon shuts down.

use std::collections::HashMap;
use std::io::{self, Write as _};

use smithay_client_toolkit::{
    data_device_manager::{
        DataDeviceManagerState, WritePipe,
        data_device::{DataDevice, DataDeviceData},
        data_source::{CopyPasteSource, DataSourceData},
    },
    globals::GlobalData,
    reexports::client::{
        Dispatch, Proxy, QueueHandle,
        backend::ObjectId,
        globals::GlobalList,
        protocol::{
            wl_data_device::WlDataDevice, wl_data_device_manager::WlDataDeviceManager,
            wl_data_source::WlDataSource, wl_seat::WlSeat,
        },
    },
};

/// Standard UTF-8 text MIME types advertised for clipboard selections.
pub const CLIPBOARD_MIME_TYPES: [&str; 3] =
    ["text/plain;charset=utf-8", "text/plain", "UTF8_STRING"];

/// Native `wl_data_device` clipboard controller owned by [`super::WaylandState`].
pub struct ClipboardState {
    manager: Option<DataDeviceManagerState>,
    devices: HashMap<ObjectId, DataDevice>,
    active_source: Option<(CopyPasteSource, Vec<u8>)>,
}

impl ClipboardState {
    /// Binds `wl_data_device_manager` if advertised by the compositor; degrades gracefully with a
    /// `stderr` warning (zero panics) when unavailable.
    pub fn bind<State>(globals: &GlobalList, qh: &QueueHandle<State>) -> Self
    where
        State: Dispatch<WlDataDeviceManager, GlobalData, State> + 'static,
    {
        let manager = match DataDeviceManagerState::bind(globals, qh) {
            Ok(mgr) => Some(mgr),
            Err(err) => {
                let mut stderr = io::stderr();
                let _ = writeln!(
                    stderr,
                    "{}: warning: wl_data_device_manager unavailable (clipboard disabled): {err}",
                    evoker_core::APP_ID
                );
                None
            }
        };

        Self {
            manager,
            devices: HashMap::new(),
            active_source: None,
        }
    }

    /// Creates and stores a `wl_data_device` for `seat` when `wl_data_device_manager` is active.
    pub fn register_seat<State>(&mut self, qh: &QueueHandle<State>, seat: &WlSeat)
    where
        State: Dispatch<WlDataDevice, DataDeviceData> + 'static,
    {
        let Some(ref manager) = self.manager else {
            return;
        };
        let seat_id = seat.id();
        if self.devices.contains_key(&seat_id) {
            return;
        }
        let device = manager.get_data_device(qh, seat);
        self.devices.insert(seat_id, device);
    }

    /// Removes and releases the `wl_data_device` associated with `seat`.
    pub fn remove_seat(&mut self, seat: &WlSeat) {
        let _ = self.devices.remove(&seat.id());
    }

    /// Publishes `text` as the current Wayland clipboard selection using `serial`.
    ///
    /// Keeps the created `CopyPasteSource` and UTF-8 bytes alive until cancelled, replaced,
    /// or [`Self::shutdown`] is called. Returns `true` if the selection was set.
    pub fn copy_text<State>(
        &mut self,
        qh: &QueueHandle<State>,
        seat_id: Option<&ObjectId>,
        text: String,
        serial: u32,
    ) -> bool
    where
        State: Dispatch<WlDataSource, DataSourceData<()>> + 'static,
    {
        let Some(ref manager) = self.manager else {
            return false;
        };
        let device = seat_id
            .and_then(|id| self.devices.get(id))
            .or_else(|| self.devices.values().next());
        let Some(device) = device else {
            return false;
        };

        let source = manager.create_copy_paste_source(qh, CLIPBOARD_MIME_TYPES);
        source.set_selection(device, serial);
        self.active_source = Some((source, text.into_bytes()));
        true
    }

    /// Serves a `wl_data_source.send` request by writing the stored UTF-8 payload to `pipe`
    /// and closing it cleanly (ignoring `BrokenPipe` without panicking).
    pub fn handle_send_request(&self, source: &WlDataSource, mut pipe: WritePipe) {
        let Some((ref active, ref payload)) = self.active_source else {
            return;
        };
        if active.inner().id() != source.id() {
            return;
        }
        if let Err(err) = pipe.write_all(payload)
            && err.kind() != io::ErrorKind::BrokenPipe
        {
            let mut stderr = io::stderr();
            let _ = writeln!(
                stderr,
                "{}: warning: clipboard write failed: {err}",
                evoker_core::APP_ID
            );
        }
        drop(pipe);
    }

    /// Releases the active `CopyPasteSource` when the compositor cancels it (ignoring stale
    /// cancellations from previously replaced sources).
    pub fn handle_cancelled(&mut self, source: &WlDataSource) {
        let matches_active = self
            .active_source
            .as_ref()
            .is_some_and(|(active, _)| active.inner().id() == source.id());
        if matches_active {
            self.active_source = None;
        }
    }

    /// Releases active selection source and per-seat data devices during daemon shutdown.
    pub fn shutdown(&mut self) {
        self.active_source = None;
        self.devices.clear();
        self.manager = None;
    }
}
