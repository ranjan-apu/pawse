use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread::{self, Thread};
use std::time::{Duration, Instant};

const CHECK_EVERY: Duration = Duration::from_secs(5);
const MAX_SILENCE_MS: u64 = 20_000;
const GRACE_MS: u64 = 60_000;
const EXIT_CODE: i32 = 70;

static DEADLINE_MS: AtomicU64 = AtomicU64::new(0);
static HEARTBEAT_MS: AtomicU64 = AtomicU64::new(0);
static THREAD: OnceLock<Thread> = OnceLock::new();

// Instant excludes system sleep on macOS, so a sleeping Mac never looks like a hang.
fn uptime_ms() -> u64 {
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_millis() as u64
}

pub fn arm(break_len: Duration) {
    let now = uptime_ms();
    HEARTBEAT_MS.store(now, Ordering::SeqCst);
    DEADLINE_MS.store(
        now + break_len.as_millis() as u64 + GRACE_MS,
        Ordering::SeqCst,
    );
    THREAD
        .get_or_init(|| thread::spawn(run).thread().clone())
        .unpark();
}

pub fn heartbeat() {
    HEARTBEAT_MS.store(uptime_ms(), Ordering::SeqCst);
}

pub fn disarm() {
    DEADLINE_MS.store(0, Ordering::SeqCst);
}

fn run() {
    loop {
        if DEADLINE_MS.load(Ordering::SeqCst) == 0 {
            thread::park();
            continue;
        }
        thread::sleep(CHECK_EVERY);
        let deadline = DEADLINE_MS.load(Ordering::SeqCst);
        if deadline == 0 {
            continue;
        }
        let now = uptime_ms();
        let silent = now.saturating_sub(HEARTBEAT_MS.load(Ordering::SeqCst));
        if now > deadline || silent > MAX_SILENCE_MS {
            eprintln!("pawse: break overlay stopped responding, exiting to release the screen");
            std::process::exit(EXIT_CODE);
        }
    }
}
