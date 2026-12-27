use std::{
    sync::{
        Arc, Mutex,
        mpsc::{self, Receiver, Sender},
    },
    time::Duration,
};

use plainleaf_app::background::{Background, State};

const SOON: Duration = Duration::from_secs(20);

/// A service whose jobs wait until the test releases them.
struct Held {
    service: Background<u32, u32>,
    release: Sender<()>,
    finished: Receiver<()>,
}

fn held(timeout: Duration, workers: usize) -> Held {
    let (release, gate) = mpsc::channel();
    let gate = Mutex::new(gate);
    let (done, finished) = mpsc::channel();
    let work = move |key: &u32| {
        gate.lock().unwrap().recv().map_err(|_| "closed".to_owned())?;
        if *key == 13 { Err("unlucky".into()) } else { Ok(key * 2) }
    };
    let notify = Arc::new(move || done.send(()).unwrap_or_default());
    Held { service: Background::new(work, workers, timeout, notify), release, finished }
}

impl Held {
    fn finish_one(&self) {
        self.release.send(()).unwrap();
        self.finished.recv_timeout(SOON).unwrap();
    }
}

#[test]
fn a_result_is_pending_until_the_work_is_done() {
    let mut held = held(SOON, 2);
    assert_eq!(held.service.get(&4), State::Pending);
    held.finish_one();
    assert_eq!(held.service.get(&4), State::Ready(8));
}

#[test]
fn a_failure_is_reported_with_its_reason() {
    let mut held = held(SOON, 2);
    held.service.get(&13);
    held.finish_one();
    assert_eq!(held.service.get(&13), State::Failed("unlucky".into()));
}

#[test]
fn a_slow_job_fails_after_the_timeout() {
    let mut held = held(Duration::ZERO, 1);
    held.service.get(&1);
    assert!(matches!(held.service.get(&1), State::Failed(_)));
}

#[test]
fn a_stuck_job_does_not_block_the_next_one() {
    let mut held = held(Duration::ZERO, 1);
    held.service.get(&1);
    held.service.get(&1);
    held.service.get(&2);
    assert_eq!(held.service.running(), 1);
}

#[test]
fn jobs_beyond_the_worker_limit_wait_their_turn() {
    let mut held = held(SOON, 1);
    held.service.get(&1);
    held.service.get(&2);
    assert_eq!(held.service.running(), 1);
    held.finish_one();
    assert_eq!(held.service.get(&1), State::Ready(2));
    held.finish_one();
    assert_eq!(held.service.get(&2), State::Ready(4));
}

#[test]
fn a_panicking_job_fails_instead_of_staying_pending() {
    let (done, finished) = mpsc::channel();
    let notify = Arc::new(move || done.send(()).unwrap_or_default());
    let work = |_: &u32| -> Result<u32, String> { panic!("broken renderer") };
    let mut service = Background::new(work, 1, SOON, notify);
    service.get(&1);
    finished.recv_timeout(SOON).unwrap();
    assert!(matches!(service.get(&1), State::Failed(_)));
}
