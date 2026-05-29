use std::io::{self, IsTerminal, Write};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use std::thread::{self, JoinHandle};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const FRAMES: &[&[&str]] = &[
    &["|", "/", "-", "\\"],
    &[".  ", ".. ", "...", " ..", "  .", "   "],
    &["[=   ]", "[ =  ]", "[  = ]", "[   =]", "[  = ]", "[ =  ]"],
    &[
        "<    ", "<<   ", "<<<  ", " <<< ", "  <<<", "   <<", "    <",
    ],
    &[
        "(o    )", "( o   )", "(  o  )", "(   o )", "(    o)", "(   o )", "(  o  )", "( o   )",
    ],
];

const WORDS: &[&str] = &[
    "thinking",
    "reading",
    "checking",
    "mapping",
    "planning",
    "reasoning",
    "validating",
    "drafting",
    "comparing",
    "assembling",
    "aligning",
    "parsing",
    "reviewing",
    "tracking",
    "shaping",
    "sifting",
    "probing",
    "measuring",
    "threading",
    "tightening",
];

pub struct ThinkingIndicator {
    enabled: bool,
    running: Option<Arc<AtomicBool>>,
    worker: Option<JoinHandle<()>>,
}

impl ThinkingIndicator {
    pub fn new() -> Self {
        Self {
            enabled: io::stderr().is_terminal(),
            running: None,
            worker: None,
        }
    }

    pub fn start(&mut self) {
        if !self.enabled || self.running.is_some() {
            return;
        }

        let running = Arc::new(AtomicBool::new(true));
        let thread_running = Arc::clone(&running);
        let handle = thread::spawn(move || run_indicator(thread_running));

        self.running = Some(running);
        self.worker = Some(handle);
    }

    pub fn stop(&mut self) {
        if let Some(running) = self.running.take() {
            running.store(false, Ordering::Relaxed);
        }

        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

impl Drop for ThinkingIndicator {
    fn drop(&mut self) {
        self.stop();
    }
}

fn run_indicator(running: Arc<AtomicBool>) {
    let mut rng = TinyRng::new();
    let frames = FRAMES[rng.index(FRAMES.len())];
    let mut word = WORDS[rng.index(WORDS.len())];
    let mut frame_index = 0usize;
    let mut ticks = 0usize;

    while running.load(Ordering::Relaxed) {
        if ticks.is_multiple_of(10) {
            word = WORDS[rng.index(WORDS.len())];
        }

        let frame = frames[frame_index % frames.len()];
        eprint!("\r\x1b[2K{frame} {word}");
        let _ = io::stderr().flush();

        frame_index = frame_index.wrapping_add(1);
        ticks = ticks.wrapping_add(1);
        thread::sleep(Duration::from_millis(120));
    }

    eprint!("\r\x1b[2K");
    let _ = io::stderr().flush();
}

struct TinyRng {
    state: u64,
}

impl TinyRng {
    fn new() -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|duration| duration.as_nanos() as u64)
            .unwrap_or(0x9e37_79b9_7f4a_7c15);
        Self {
            state: nanos ^ 0xa076_1d64_78bd_642f,
        }
    }

    fn index(&mut self, len: usize) -> usize {
        debug_assert!(len > 0);
        (self.next() as usize) % len
    }

    fn next(&mut self) -> u64 {
        self.state = self
            .state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        self.state
    }
}
