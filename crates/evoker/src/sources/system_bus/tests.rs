use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::task::{Poll, Wake, Waker};

use calloop::channel;
use evoker_core::ipc::PowerProfileKind;
use zbus::OwnedVariant;

use super::{
    EventEmitter, PowerProfilesStatus, ProfileSet, ShutdownSignal, SystemBusCommand,
    SystemBusEvent, UPOWER_TYPE_BATTERY, UpowerDeviceState,
};

struct CountingWaker(AtomicUsize);

impl Wake for CountingWaker {
    fn wake(self: Arc<Self>) {
        self.0.fetch_add(1, Ordering::SeqCst);
    }

    fn wake_by_ref(self: &Arc<Self>) {
        self.0.fetch_add(1, Ordering::SeqCst);
    }
}

#[test]
fn command_queue_is_fifo_and_rejects_after_close_or_stop() {
    let signal = ShutdownSignal::new();
    assert!(signal.push(SystemBusCommand::Suspend));
    assert!(signal.push(SystemBusCommand::SetPowerProfile(
        PowerProfileKind::Balanced
    )));
    assert_eq!(signal.pop(), Some(SystemBusCommand::Suspend));
    assert_eq!(
        signal.pop(),
        Some(SystemBusCommand::SetPowerProfile(
            PowerProfileKind::Balanced
        ))
    );
    assert_eq!(signal.pop(), None);

    signal.mark_closed();
    assert!(!signal.push(SystemBusCommand::Reboot));

    let stopped = ShutdownSignal::new();
    stopped.trigger();
    assert!(!stopped.push(SystemBusCommand::PowerOff));
}

#[test]
fn shutdown_signal_wakes_registered_waker_on_command_and_trigger() {
    let signal = ShutdownSignal::new();
    let counter = Arc::new(CountingWaker(AtomicUsize::new(0)));
    let waker = Waker::from(Arc::clone(&counter));

    assert_eq!(signal.poll_pop(&waker), Poll::Pending);
    assert_eq!(counter.0.load(Ordering::SeqCst), 0);

    assert!(signal.push(SystemBusCommand::SetPowerProfile(
        PowerProfileKind::Performance
    )));
    assert_eq!(counter.0.load(Ordering::SeqCst), 1);
    assert_eq!(
        signal.poll_pop(&waker),
        Poll::Ready(Some(SystemBusCommand::SetPowerProfile(
            PowerProfileKind::Performance
        )))
    );

    assert_eq!(signal.poll_pop(&waker), Poll::Pending);
    signal.trigger();
    assert_eq!(counter.0.load(Ordering::SeqCst), 2);
    assert_eq!(signal.poll_pop(&waker), Poll::Ready(None));
}

#[test]
fn upower_property_changes_and_power_profile_updates_emit_events() {
    let (tx, rx) = channel::channel();
    let mut emitter = EventEmitter::new(&tx);

    let mut upower = UpowerDeviceState {
        is_present: true,
        device_type: UPOWER_TYPE_BATTERY,
        percentage: 44.0,
        state: 2, // discharging
    };
    assert!(emitter.battery(upower.reading()));

    let mut changed = HashMap::new();
    changed.insert("Percentage".to_owned(), OwnedVariant::from(55.0_f64));
    changed.insert("State".to_owned(), OwnedVariant::from(1_u32)); // charging
    assert!(upower.apply_changes(&changed));
    assert!(emitter.battery(upower.reading()));
    // Duplicate reading is suppressed by EventEmitter.
    assert!(emitter.battery(upower.reading()));

    let available = ProfileSet::from_names(["power-saver", "balanced", "performance"]);
    assert!(emitter.power_profiles(PowerProfilesStatus::Present {
        active: PowerProfileKind::Balanced,
        available,
    }));
    assert!(emitter.power_profiles(PowerProfilesStatus::Present {
        active: PowerProfileKind::Performance,
        available,
    }));
    // Duplicate profile status is suppressed.
    assert!(emitter.power_profiles(PowerProfilesStatus::Present {
        active: PowerProfileKind::Performance,
        available,
    }));

    let first_bat = rx.try_recv().ok();
    let second_bat = rx.try_recv().ok();
    let first_prof = rx.try_recv().ok();
    let second_prof = rx.try_recv().ok();
    assert!(rx.try_recv().is_err());

    assert!(matches!(first_bat, Some(SystemBusEvent::Battery(Some(b))) if b.percent == 44));
    assert!(matches!(
        second_bat,
        Some(SystemBusEvent::Battery(Some(b))) if b.percent == 55 && b.charging
    ));
    assert_eq!(
        first_prof,
        Some(SystemBusEvent::PowerProfiles(
            PowerProfilesStatus::Present {
                active: PowerProfileKind::Balanced,
                available,
            }
        ))
    );
    assert_eq!(
        second_prof,
        Some(SystemBusEvent::PowerProfiles(
            PowerProfilesStatus::Present {
                active: PowerProfileKind::Performance,
                available,
            }
        ))
    );
}

#[test]
fn logind_methods_map_to_manager_calls() {
    assert_eq!(SystemBusCommand::Suspend.logind_method(), Some("Suspend"));
    assert_eq!(SystemBusCommand::Reboot.logind_method(), Some("Reboot"));
    assert_eq!(SystemBusCommand::PowerOff.logind_method(), Some("PowerOff"));
    assert_eq!(
        SystemBusCommand::SetPowerProfile(PowerProfileKind::Balanced).logind_method(),
        None
    );
}
