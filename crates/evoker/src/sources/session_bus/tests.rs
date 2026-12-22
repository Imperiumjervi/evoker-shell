use std::io;
use std::pin::Pin;
use std::sync::{Arc, mpsc};
use std::task::{Context, Poll};
use std::thread;
use std::time::Duration;

use super::{
    CommandQueue, MprisCommand, SessionBusCommand, SessionItem, is_fatal_peer_error,
    next_event_from_stream, should_continue_after_call, unwrap_property_or_bail,
};

struct PendingMessageStream;

impl zbus::export::futures_core::Stream for PendingMessageStream {
    type Item = zbus::Result<zbus::Message>;

    fn poll_next(self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        Poll::Pending
    }
}

#[test]
fn command_queue_wakes_pending_next_event_fifo_without_lost_wakeups() {
    let queue = Arc::new(CommandQueue::new());
    let consumer_q = Arc::clone(&queue);
    let (done_tx, done_rx) = mpsc::channel();

    let consumer = thread::spawn(move || {
        let received = zbus::block_on(async move {
            let mut stream = PendingMessageStream;
            let mut out = Vec::new();
            loop {
                match next_event_from_stream(&mut stream, &consumer_q).await {
                    SessionItem::Command(cmd) => out.push(cmd),
                    SessionItem::Shutdown => break,
                    SessionItem::Message(_) => unreachable!("pending stream yields nothing"),
                }
            }
            out
        });
        let _ = done_tx.send(received);
    });

    let expected = vec![
        SessionBusCommand::Mpris(MprisCommand::PlayPause {
            bus_name: "org.mpris.MediaPlayer2.mpd".to_owned(),
        }),
        SessionBusCommand::Mpris(MprisCommand::Next {
            bus_name: "org.mpris.MediaPlayer2.mpd".to_owned(),
        }),
        SessionBusCommand::Mpris(MprisCommand::Previous {
            bus_name: "org.mpris.MediaPlayer2.mpd".to_owned(),
        }),
    ];

    // Allow the consumer task to park in `Poll::Pending` before waking it across threads.
    thread::sleep(Duration::from_millis(20));
    queue.push(expected[0].clone());
    thread::sleep(Duration::from_millis(10));
    queue.push(expected[1].clone());
    queue.push(expected[2].clone());
    thread::sleep(Duration::from_millis(10));
    queue.shutdown();

    let received = done_rx
        .recv_timeout(Duration::from_secs(2))
        .expect("next_event must wake from Pending without lost wakeups");
    consumer
        .join()
        .expect("consumer thread should exit cleanly");
    assert_eq!(received, expected);
}

#[test]
fn timeout_or_proxy_failure_does_not_block_subsequent_mpris_commands() {
    let timeout_err = zbus::Error::InputOutput(Arc::new(io::Error::new(
        io::ErrorKind::TimedOut,
        "method call timed out",
    )));
    let no_reply_err = zbus::Error::FDO(Box::new(zbus::fdo::Error::NoReply(
        "peer did not reply".to_owned(),
    )));
    let vanished_err = zbus::Error::FDO(Box::new(zbus::fdo::Error::ServiceUnknown(
        "org.mpris.MediaPlayer2.hung".to_owned(),
    )));
    let missing_prop_err = zbus::Error::FDO(Box::new(zbus::fdo::Error::UnknownProperty(
        "Rate".to_owned(),
    )));

    assert!(is_fatal_peer_error(&timeout_err));
    assert!(is_fatal_peer_error(&no_reply_err));
    assert!(is_fatal_peer_error(&vanished_err));
    assert!(!is_fatal_peer_error(&missing_prop_err));

    assert_eq!(unwrap_property_or_bail::<String>(Err(timeout_err)), None);
    assert_eq!(
        unwrap_property_or_bail::<String>(Err(missing_prop_err)),
        Some(String::new())
    );

    let queue = Arc::new(CommandQueue::new());
    queue.push(SessionBusCommand::Mpris(MprisCommand::PlayPause {
        bus_name: "org.mpris.MediaPlayer2.hung".to_owned(),
    }));
    queue.push(SessionBusCommand::Mpris(MprisCommand::PlayPause {
        bus_name: "org.mpris.MediaPlayer2.mpd".to_owned(),
    }));
    queue.push(SessionBusCommand::Mpris(MprisCommand::Next {
        bus_name: "org.mpris.MediaPlayer2.mpd".to_owned(),
    }));

    let processed = zbus::block_on(async {
        let mut stream = PendingMessageStream;
        let mut log = Vec::new();
        for _ in 0..3 {
            let SessionItem::Command(SessionBusCommand::Mpris(cmd)) =
                next_event_from_stream(&mut stream, &queue).await
            else {
                panic!("expected queued MPRIS command");
            };
            match cmd {
                MprisCommand::PlayPause { bus_name } => {
                    let call_res: zbus::Result<()> = if bus_name.ends_with(".hung") {
                        Err(zbus::Error::InputOutput(Arc::new(io::Error::new(
                            io::ErrorKind::TimedOut,
                            "hung player",
                        ))))
                    } else {
                        Ok(())
                    };
                    if should_continue_after_call(&call_res) {
                        log.push(format!("ok:PlayPause:{bus_name}"));
                    } else {
                        log.push(format!("bailed:PlayPause:{bus_name}"));
                    }
                }
                MprisCommand::Next { bus_name } => {
                    log.push(format!("ok:Next:{bus_name}"));
                }
                _ => unreachable!(),
            }
        }
        log
    });

    assert_eq!(
        processed,
        vec![
            "bailed:PlayPause:org.mpris.MediaPlayer2.hung",
            "ok:PlayPause:org.mpris.MediaPlayer2.mpd",
            "ok:Next:org.mpris.MediaPlayer2.mpd",
        ]
    );
}
