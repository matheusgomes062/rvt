//! Demo mode: the worker against the core's in-memory fake mouse and fake receiver.
//! Backups stay in memory so the real backup folder never sees the fake.

use crate::pages::days_from_civil;
use crate::worker::{BackupStore, Emit, Opened, Opener, ReceiverOpener, Worker};
use rvt::backup::Backup;
use rvt::error::Error;
use rvt::fake::{Fake, FakeReceiver};
use rvt::macros::{Event, Macro, PlayMode};
use rvt::pairing::{PairTiming, ReceiverPort};
use rvt::profile;
use rvt::protocol::{FRAME_LEN, REPLY_LEN};
use rvt::transport::Transport;
use std::sync::{Arc, Mutex};
use std::time::Duration;

const FIXTURE: &[u8] = include_bytes!("../../tests/fixtures/vt7max_profile0.bin");

fn at(y: i64, m: u32, d: u32, hh: u64, mm: u64) -> u64 {
    days_from_civil(y, m, d) as u64 * 86_400 + hh * 3600 + mm * 60
}

fn with_checksum(mut block: Vec<u8>) -> Vec<u8> {
    let sum = profile::checksum(&block);
    block[1020..1024].copy_from_slice(&sum.to_le_bytes());
    block
}

/// Two backups to look at: one older with other settings, one equal to the mouse.
pub fn backups() -> Vec<(String, Backup)> {
    let mut older = FIXTURE.to_vec();
    older[usize::from(profile::OFF_POLLING)] = 0x01; // 1000 Hz
    older[usize::from(profile::OFF_SLEEP)] = 10;
    older[usize::from(profile::OFF_DPI_X) + 2..usize::from(profile::OFF_DPI_X) + 4]
        .copy_from_slice(&1000u16.to_le_bytes());
    older[usize::from(profile::OFF_DPI_Y) + 2..usize::from(profile::OFF_DPI_Y) + 4]
        .copy_from_slice(&1000u16.to_le_bytes());
    let fw = Some("1.45".to_string());
    vec![
        (
            "demo-1".into(),
            Backup { profile: 0, created: at(2026, 1, 10, 12, 0), mouse_pid: Some(0x4616), firmware: fw.clone(), block: with_checksum(older) },
        ),
        (
            "demo-2".into(),
            Backup { profile: 0, created: at(2026, 1, 12, 15, 30), mouse_pid: Some(0x4616), firmware: fw, block: FIXTURE.to_vec() },
        ),
    ]
}

/// The two macros the demo mouse holds.
pub fn demo_macros() -> Vec<Macro> {
    vec![
        Macro {
            name: "Copiar e colar".into(),
            mode: PlayMode::Repeat(1),
            events: vec![
                Event::key(0xE0, true, 10),
                Event::key(0x06, true, 30),
                Event::key(0x06, false, 10),
                Event::key(0x19, true, 30),
                Event::key(0x19, false, 10),
                Event::key(0xE0, false, 0),
            ],
        },
        Macro {
            name: "Clique duplo".into(),
            mode: PlayMode::Repeat(1),
            events: vec![
                Event::button(0, true, 20),
                Event::button(0, false, 50),
                Event::button(0, true, 20),
                Event::button(0, false, 0),
            ],
        },
    ]
}

/// The demo mouse: the fixture as profile 1, a second profile and two macros.
pub fn demo_fake() -> Fake {
    let mut f = Fake::new();
    f.name_profile(1, "Trabalho");
    for (i, m) in demo_macros().iter().enumerate() {
        f.put_macro(i, &m.encode().expect("demo macro"), &m.name);
    }
    f
}

/// A receiver shared between opens, so what a pairing changes stays.
#[derive(Clone)]
pub struct SharedReceiver(pub Arc<Mutex<FakeReceiver>>);

impl SharedReceiver {
    fn with<R>(&self, f: impl FnOnce(&mut FakeReceiver) -> R) -> R {
        let mut g = self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        f(&mut g)
    }
}

impl Transport for SharedReceiver {
    fn exchange(&mut self, payload: &[u8; FRAME_LEN]) -> Result<[u8; REPLY_LEN], Error> {
        self.with(|r| r.exchange(payload))
    }
    fn read_status(&mut self, timeout: Duration) -> Result<Option<Vec<u8>>, Error> {
        self.with(|r| r.read_status(timeout))
    }
}

impl ReceiverPort for SharedReceiver {
    fn receivers(&mut self) -> Result<Vec<u16>, Error> {
        self.with(|r| r.receivers())
    }
    fn cables(&mut self) -> Result<Vec<u16>, Error> {
        self.with(|r| r.cables())
    }
    fn pid(&self) -> u16 {
        self.with(|r| r.pid())
    }
    fn reopen(&mut self, pid: u16) -> Result<(), Error> {
        self.with(|r| r.reopen(pid))
    }
}

/// The demo receiver: it pairs after about five seconds of polling.
pub fn demo_receiver() -> SharedReceiver {
    let mut r = FakeReceiver::new();
    r.pairing_ends_after = Some(50);
    SharedReceiver(Arc::new(Mutex::new(r)))
}

pub fn receiver_opener(r: SharedReceiver) -> ReceiverOpener {
    Box::new(move || Ok(Box::new(r.clone()) as Box<dyn ReceiverPort>))
}

/// A worker whose device is a fresh demo fake, set up by `setup` each time it is opened.
pub fn worker(setup: impl Fn(&mut Fake) + Send + 'static, emit: Emit) -> Worker {
    worker_with_receiver(setup, demo_receiver(), emit)
}

/// The demo mouse, shared between opens, so a reconnect finds what was written.
#[derive(Clone)]
pub struct SharedFake(pub Arc<Mutex<Fake>>);

impl Transport for SharedFake {
    fn exchange(&mut self, payload: &[u8; FRAME_LEN]) -> Result<[u8; REPLY_LEN], Error> {
        self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner).exchange(payload)
    }
    fn read_status(&mut self, timeout: Duration) -> Result<Option<Vec<u8>>, Error> {
        self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner).read_status(timeout)
    }
    fn note_pause(&mut self, d: Duration) {
        self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner).note_pause(d);
    }
}

pub fn worker_with_receiver(setup: impl Fn(&mut Fake) + Send + 'static, receiver: SharedReceiver, emit: Emit) -> Worker {
    worker_shared(setup, receiver, emit).0
}

/// The demo worker and a handle on its mouse.
pub fn worker_shared(setup: impl Fn(&mut Fake), receiver: SharedReceiver, emit: Emit) -> (Worker, SharedFake) {
    let mut f = demo_fake();
    setup(&mut f);
    let mouse = SharedFake(Arc::new(Mutex::new(f)));
    let handle = mouse.clone();
    let opener: Opener = Box::new(move || Ok(Opened { transport: Box::new(mouse.clone()), usb_pid: 0x1416 }));
    let mut w = Worker::new(opener, Box::new(|| false), BackupStore::Memory(backups()), emit);
    w.receiver_opener = Some(receiver_opener(receiver));
    w.pair_timing = PairTiming { poll_interval: Duration::from_millis(100), ..PairTiming::VENDOR };
    (w, handle)
}
