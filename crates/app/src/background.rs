//! Slow work on background threads, with a cache and a timeout.

use std::{
    collections::HashMap,
    hash::Hash,
    panic::{AssertUnwindSafe, catch_unwind},
    sync::{
        Arc,
        mpsc::{self, Receiver, Sender},
    },
    thread,
    time::{Duration, Instant},
};

const CACHED: usize = 512;
const WAITING: usize = 64;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum State<V> {
    Pending,
    Ready(V),
    Failed(String),
}

enum Entry<V> {
    Waiting,
    Running { since: Instant },
    Done(State<V>),
}

/// Called from another thread when there is news.
pub type Notify = Arc<dyn Fn() + Send + Sync>;

type Work<K, V> = Arc<dyn Fn(&K) -> Result<V, String> + Send + Sync>;

type Channel<T> = (Sender<T>, Receiver<T>);

/// Computes a value per key. A thread can't be stopped safely, so a job that
/// takes too long is abandoned and reported as failed.
pub struct Background<K, V> {
    work: Work<K, V>,
    workers: usize,
    timeout: Duration,
    notify: Notify,
    entries: HashMap<K, (u64, Entry<V>)>,
    waiting: Vec<K>,
    clock: u64,
    results: Channel<(K, State<V>)>,
}

impl<K, V> Background<K, V>
where
    K: Clone + Eq + Hash + Send + 'static,
    V: Clone + Send + 'static,
{
    pub fn new(
        work: impl Fn(&K) -> Result<V, String> + Send + Sync + 'static,
        workers: usize,
        timeout: Duration,
        notify: Notify,
    ) -> Self {
        Self {
            work: Arc::new(work),
            workers,
            timeout,
            notify,
            entries: HashMap::new(),
            waiting: vec![],
            clock: 0,
            results: mpsc::channel(),
        }
    }

    /// The value for `key`. The first call starts the work.
    pub fn get(&mut self, key: &K) -> State<V> {
        self.update();
        self.clock += 1;
        if let Some((used, entry)) = self.entries.get_mut(key) {
            *used = self.clock;
            return match entry {
                Entry::Done(state) => state.clone(),
                _ => State::Pending,
            };
        }
        self.make_room();
        self.entries.insert(key.clone(), (self.clock, Entry::Waiting));
        self.waiting.push(key.clone());
        self.start_waiting();
        State::Pending
    }

    pub fn running(&self) -> usize {
        self.entries.values().filter(|(_, entry)| matches!(entry, Entry::Running { .. })).count()
    }

    /// Whether any value is still on its way.
    pub fn is_busy(&self) -> bool {
        !self.waiting.is_empty() || self.running() > 0
    }

    fn update(&mut self) {
        while let Ok((key, state)) = self.results.1.try_recv() {
            if let Some((_, entry)) = self.entries.get_mut(&key) {
                *entry = Entry::Done(state);
            }
        }
        for (_, entry) in self.entries.values_mut() {
            if matches!(entry, Entry::Running { since } if since.elapsed() >= self.timeout) {
                *entry = Entry::Done(State::Failed("This took too long to draw.".into()));
            }
        }
        self.start_waiting();
    }

    fn start_waiting(&mut self) {
        while self.running() < self.workers
            && let Some(key) = self.waiting.pop()
        {
            let Some((_, entry)) = self.entries.get_mut(&key) else { continue };
            *entry = Entry::Running { since: Instant::now() };
            let (work, notify, results) =
                (self.work.clone(), self.notify.clone(), self.results.0.clone());
            thread::spawn(move || {
                let state = match catch_unwind(AssertUnwindSafe(|| work(&key))) {
                    Ok(Ok(value)) => State::Ready(value),
                    Ok(Err(reason)) => State::Failed(reason),
                    Err(_) => State::Failed("The renderer stopped unexpectedly.".into()),
                };
                // The service may be gone by now, and then nobody is waiting.
                let _ = results.send((key, state));
                notify();
            });
        }
    }

    /// Forgets the oldest values and the oldest work that hasn't started.
    fn make_room(&mut self) {
        if self.waiting.len() >= WAITING {
            let key = self.waiting.remove(0);
            self.entries.remove(&key);
        }
        if self.entries.len() >= CACHED {
            let mut used: Vec<u64> = self.entries.values().map(|(used, _)| *used).collect();
            used.sort_unstable();
            let oldest = used[CACHED / 4];
            self.entries
                .retain(|_, (used, entry)| *used > oldest || !matches!(entry, Entry::Done(_)));
        }
    }
}
