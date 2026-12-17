use crate::{
    media::{Control, Output, Player},
    Action,
};
use std::{
    sync::mpsc::{self, Receiver, RecvTimeoutError, SyncSender},
    time::Duration,
};
use tao::event_loop::EventLoopProxy;
use windows::Win32::System::WinRT::{RoInitialize, RO_INIT_MULTITHREADED};

pub enum Request {
    Visible(u64, bool),
    Command(Control),
}

pub fn start(proxy: EventLoopProxy<Action>) -> SyncSender<Request> {
    let (tx, rx) = mpsc::sync_channel(12);
    std::thread::spawn(move || {
        if unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.is_err() {
            crate::native::alert("Unable to initialize Windows media controls.");
            return;
        }
        run(rx, proxy);
    });
    tx
}

fn run(rx: Receiver<Request>, proxy: EventLoopProxy<Action>) {
    let mut player = Player::default();
    let mut visible = false;
    let mut epoch = 0;
    let mut delay = Duration::ZERO;
    loop {
        let request = if visible {
            rx.recv_timeout(delay)
        } else {
            rx.recv().map_err(|_| RecvTimeoutError::Disconnected)
        };
        let command = match request {
            Err(RecvTimeoutError::Disconnected) => break,
            Err(RecvTimeoutError::Timeout) => None,
            Ok(Request::Visible(n, show)) => {
                visible = show;
                epoch = n;
                player.clear();
                if !visible {
                    continue;
                }
                None
            }
            Ok(Request::Command(c)) => Some(c),
        };
        delay = Duration::from_millis(if command.is_some() { 150 } else { 1000 });
        player.poll(command, |output| {
            if visible {
                if matches!(output, Output::Waiting) {
                    delay = Duration::from_secs(3);
                }
                let _ = proxy.send_event(Action::Media(epoch, output));
            }
        });
        if !visible {
            player.clear();
        }
    }
}
