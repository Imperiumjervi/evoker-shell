//! Native Wayland clipboard (`wl_data_device`) and event-driven clipboard history listener
//! (`ext-data-control-v1` with `zwlr_data_control_v1` fallback) without external helpers.
//!
//! Keeps the active `CopyPasteSource` alive inside `ClipboardState` after `evoker:launcher`
//! closes so paste requests continue to be served until the compositor sends `cancelled`,
//! another selection replaces it, or the daemon shuts down.

use std::collections::HashMap;
use std::io::{self, Write as _};
use std::os::fd::{AsFd as _, OwnedFd};

use smithay_client_toolkit::{
    data_device_manager::{
        DataDeviceManagerState, WritePipe,
        data_device::{DataDevice, DataDeviceData},
        data_source::{CopyPasteSource, DataSourceData},
    },
    globals::GlobalData,
    reexports::{
        client::{
            Dispatch, Proxy, QueueHandle,
            backend::ObjectId,
            globals::GlobalList,
            protocol::{
                wl_data_device::WlDataDevice, wl_data_device_manager::WlDataDeviceManager,
                wl_data_source::WlDataSource, wl_seat::WlSeat,
            },
        },
        protocols_wlr::data_control::v1::client::{
            zwlr_data_control_device_v1::ZwlrDataControlDeviceV1,
            zwlr_data_control_manager_v1::ZwlrDataControlManagerV1,
            zwlr_data_control_offer_v1::ZwlrDataControlOfferV1,
        },
    },
};
use wayland_protocols::ext::data_control::v1::client::{
    ext_data_control_device_v1::ExtDataControlDeviceV1,
    ext_data_control_manager_v1::ExtDataControlManagerV1,
    ext_data_control_offer_v1::ExtDataControlOfferV1,
};

use crate::sources::clipboard_history::{create_nonblocking_pipe, select_text_mime};

/// Standard UTF-8 text MIME types advertised for clipboard selections.
pub const CLIPBOARD_MIME_TYPES: [&str; 3] =
    ["text/plain;charset=utf-8", "text/plain", "UTF8_STRING"];

/// Maximum MIME entries recorded per pending offer to avoid unbounded growth.
const MAX_MIMES_PER_OFFER: usize = 64;

/// Maximum tracked pending offers before pruning stale entries.
const MAX_PENDING_OFFERS: usize = 32;

enum DataControlManager {
    Ext(ExtDataControlManagerV1),
    Wlr(ZwlrDataControlManagerV1),
}

impl DataControlManager {
    fn destroy(self) {
        match self {
            Self::Ext(mgr) => mgr.destroy(),
            Self::Wlr(mgr) => mgr.destroy(),
        }
    }
}

enum DataControlDevice {
    Ext(ExtDataControlDeviceV1),
    Wlr(ZwlrDataControlDeviceV1),
}

impl DataControlDevice {
    fn destroy(self) {
        match self {
            Self::Ext(dev) => dev.destroy(),
            Self::Wlr(dev) => dev.destroy(),
        }
    }
}

/// Active data-control offer proxy (`ext-data-control-v1` or `zwlr-data-control-v1`).
pub enum DataControlOffer {
    Ext(ExtDataControlOfferV1),
    Wlr(ZwlrDataControlOfferV1),
}

impl DataControlOffer {
    fn id(&self) -> ObjectId {
        match self {
            Self::Ext(offer) => offer.id(),
            Self::Wlr(offer) => offer.id(),
        }
    }

    fn receive(&self, mime_type: String, fd: std::os::fd::BorrowedFd<'_>) {
        match self {
            Self::Ext(offer) => offer.receive(mime_type, fd),
            Self::Wlr(offer) => offer.receive(mime_type, fd),
        }
    }

    fn destroy(self) {
        match self {
            Self::Ext(offer) => offer.destroy(),
            Self::Wlr(offer) => offer.destroy(),
        }
    }
}

/// Native `wl_data_device` clipboard controller + data-control listener owned by [`super::WaylandState`].
pub struct ClipboardState {
    manager: Option<DataDeviceManagerState>,
    devices: HashMap<ObjectId, DataDevice>,
    active_source: Option<(CopyPasteSource, Vec<u8>)>,
    control_manager: Option<DataControlManager>,
    control_devices: HashMap<ObjectId, DataControlDevice>,
    pending_offers: HashMap<ObjectId, Vec<String>>,
    active_control_offer: Option<DataControlOffer>,
}

impl ClipboardState {
    /// Binds `wl_data_device_manager` and a data-control manager (`ext-data-control-v1` preferred,
    /// `zwlr_data_control_v1` fallback) if advertised by the compositor; degrades gracefully with
    /// a single `stderr` warning (zero panics) when unavailable.
    pub fn bind<State>(globals: &GlobalList, qh: &QueueHandle<State>) -> Self
    where
        State: Dispatch<WlDataDeviceManager, GlobalData, State>
            + Dispatch<ExtDataControlManagerV1, ()>
            + Dispatch<ZwlrDataControlManagerV1, ()>
            + 'static,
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

        let control_manager = if let Ok(ext) =
            globals.bind::<ExtDataControlManagerV1, _, _>(qh, 1..=1, ())
        {
            Some(DataControlManager::Ext(ext))
        } else if let Ok(wlr) = globals.bind::<ZwlrDataControlManagerV1, _, _>(qh, 1..=2, ()) {
            Some(DataControlManager::Wlr(wlr))
        } else {
            let mut stderr = io::stderr();
            let _ = writeln!(
                stderr,
                "{}: warning: ext-data-control-v1 and zwlr_data_control_v1 unavailable (clipboard history disabled)",
                evoker_core::APP_ID
            );
            None
        };

        Self {
            manager,
            devices: HashMap::new(),
            active_source: None,
            control_manager,
            control_devices: HashMap::new(),
            pending_offers: HashMap::new(),
            active_control_offer: None,
        }
    }

    /// Creates and stores both `wl_data_device` and data-control device for `seat` when active.
    pub fn register_seat<State>(&mut self, qh: &QueueHandle<State>, seat: &WlSeat)
    where
        State: Dispatch<WlDataDevice, DataDeviceData>
            + Dispatch<ExtDataControlDeviceV1, ObjectId>
            + Dispatch<ZwlrDataControlDeviceV1, ObjectId>
            + 'static,
    {
        let seat_id = seat.id();

        if let Some(ref manager) = self.manager
            && !self.devices.contains_key(&seat_id)
        {
            let device = manager.get_data_device(qh, seat);
            self.devices.insert(seat_id.clone(), device);
        }

        if let Some(ref control_mgr) = self.control_manager
            && !self.control_devices.contains_key(&seat_id)
        {
            let control_dev = match control_mgr {
                DataControlManager::Ext(mgr) => {
                    DataControlDevice::Ext(mgr.get_data_device(seat, qh, seat_id.clone()))
                }
                DataControlManager::Wlr(mgr) => {
                    DataControlDevice::Wlr(mgr.get_data_device(seat, qh, seat_id.clone()))
                }
            };
            self.control_devices.insert(seat_id, control_dev);
        }
    }

    /// Removes and releases the `wl_data_device` and data-control device associated with `seat`.
    pub fn remove_seat(&mut self, seat: &WlSeat) {
        let seat_id = seat.id();
        let _ = self.devices.remove(&seat_id);
        if let Some(dev) = self.control_devices.remove(&seat_id) {
            dev.destroy();
        }
    }

    /// Records a MIME type advertised by a data-control offer prior to `selection`.
    pub fn record_offer_mime(&mut self, offer_id: ObjectId, mime_type: String) {
        if self.pending_offers.len() >= MAX_PENDING_OFFERS
            && !self.pending_offers.contains_key(&offer_id)
        {
            self.pending_offers.clear();
        }
        let mimes = self.pending_offers.entry(offer_id).or_default();
        if mimes.len() < MAX_MIMES_PER_OFFER {
            mimes.push(mime_type);
        }
    }

    /// Discards a primary-selection offer immediately (we only track regular clipboard history).
    pub fn ignore_primary_selection_offer(&mut self, offer: Option<DataControlOffer>) {
        if let Some(offer) = offer {
            let _ = self.pending_offers.remove(&offer.id());
            offer.destroy();
        }
    }

    /// Handles a `selection` event on a data-control device.
    ///
    /// If the offer advertises a supported UTF-8 text MIME type, initiates a non-blocking
    /// `receive(mime, write_fd)` and returns the non-blocking `read_fd` for `calloop` polling.
    pub fn handle_selection_offer(&mut self, offer: Option<DataControlOffer>) -> Option<OwnedFd> {
        if let Some(prev) = self.active_control_offer.take() {
            prev.destroy();
        }

        let offer = offer?;
        let offer_id = offer.id();
        let mimes = self.pending_offers.remove(&offer_id).unwrap_or_default();

        let Some(chosen_mime) = select_text_mime(&mimes) else {
            offer.destroy();
            return None;
        };

        let (read_fd, write_fd) = match create_nonblocking_pipe() {
            Ok(pair) => pair,
            Err(err) => {
                let mut stderr = io::stderr();
                let _ = writeln!(
                    stderr,
                    "{}: warning: failed creating clipboard pipe: {err}",
                    evoker_core::APP_ID
                );
                offer.destroy();
                return None;
            }
        };

        offer.receive(chosen_mime.to_owned(), write_fd.as_fd());
        drop(write_fd);
        self.active_control_offer = Some(offer);
        Some(read_fd)
    }

    /// Removes and destroys a data-control device that received `finished` from the compositor.
    pub fn handle_control_device_finished(&mut self, seat_id: &ObjectId) {
        if let Some(dev) = self.control_devices.remove(seat_id) {
            dev.destroy();
        }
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

    /// Serves a `wl_data_source.send` request without blocking the main Wayland loop.
    ///
    /// Small payloads are still written off-thread so a stalled peer never freezes the shell.
    pub fn handle_send_request(&self, source: &WlDataSource, mut pipe: WritePipe) {
        let Some((ref active, ref payload)) = self.active_source else {
            return;
        };
        if active.inner().id() != source.id() {
            return;
        }
        let data = payload.clone();
        let _ = std::thread::Builder::new()
            .name("evoker-clip-send".to_owned())
            .spawn(move || {
                if let Err(err) = pipe.write_all(&data)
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
            });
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

    /// Releases active selection source, data-control devices/manager, and per-seat data devices
    /// during daemon shutdown.
    pub fn shutdown(&mut self) {
        if let Some(offer) = self.active_control_offer.take() {
            offer.destroy();
        }
        self.pending_offers.clear();
        for (_, dev) in self.control_devices.drain() {
            dev.destroy();
        }
        if let Some(mgr) = self.control_manager.take() {
            mgr.destroy();
        }
        self.active_source = None;
        self.devices.clear();
        self.manager = None;
    }
}
