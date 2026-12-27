//! A document together with its display blocks.

use std::{
    sync::{
        Arc,
        mpsc::{self, Receiver, Sender},
    },
    thread,
};

use plainleaf_core::{Block, DisplayDocument, Document, Edit, Parser, Text};

use crate::background::Notify;

/// Documents up to this size are parsed completely on every edit.
const DIRECT: usize = 32 * 1024;

pub type ParserFactory = Arc<dyn Fn() -> Box<dyn Parser> + Send + Sync>;

struct Job {
    text: Text,
    edits: Vec<Edit>,
    revision: u64,
}

type Parsed = (u64, Vec<Arc<Block>>);

/// Keeps the blocks in step with the text. In long documents an edit is
/// patched in at once and a full parse follows in the background.
pub struct Buffer {
    document: Document,
    display: DisplayDocument,
    new_parser: ParserFactory,
    notify: Notify,
    worker: Option<(Sender<Job>, Receiver<Parsed>)>,
}

impl Buffer {
    pub fn new(text: &str, new_parser: ParserFactory, notify: Notify) -> Self {
        let document = Document::new(text);
        let display = DisplayDocument::new(new_parser().update(document.text(), &[]).blocks);
        Self { document, display, new_parser, notify, worker: None }
    }

    /// Chooses who hears about finished background parses.
    pub fn set_notify(&mut self, notify: Notify) {
        self.notify = notify;
    }

    pub fn document(&self) -> &Document {
        &self.document
    }

    pub fn display(&self) -> &DisplayDocument {
        &self.display
    }

    /// Runs `change` on the document and updates the blocks if it was edited.
    pub fn edit<R>(&mut self, change: impl FnOnce(&mut Document) -> R) -> R {
        let result = change(&mut self.document);
        let edits = self.document.take_pending_edits();
        if !edits.is_empty() {
            self.refresh(edits);
        }
        result
    }

    /// Takes over a finished background parse. Returns whether there was one
    /// for the current text.
    pub fn sync(&mut self) -> bool {
        let Some((_, results)) = &self.worker else { return false };
        let current = results.try_iter().filter(|(at, _)| *at == self.document.revision()).last();
        let found = current.is_some();
        if let Some((_, blocks)) = current {
            self.display.reconcile(blocks);
        }
        found
    }

    fn refresh(&mut self, edits: Vec<Edit>) {
        let text = self.document.text();
        if text.len() <= DIRECT {
            let blocks = (self.new_parser)().update(text, &[]).blocks;
            self.display.reconcile(blocks);
            self.worker = None;
            return;
        }
        self.display.patch(text, &edits, &*self.new_parser);
        let job = Job { text: text.clone(), edits, revision: self.document.revision() };
        let (jobs, _) = self
            .worker
            .get_or_insert_with(|| start_worker((self.new_parser)(), self.notify.clone()));
        if jobs.send(job).is_err() {
            // The parser crashed. The patched blocks stay, and the next edit
            // starts a new parser.
            self.worker = None;
        }
    }
}

fn start_worker(mut parser: Box<dyn Parser>, notify: Notify) -> (Sender<Job>, Receiver<Parsed>) {
    let (jobs, queue) = mpsc::channel::<Job>();
    let (results, parsed) = mpsc::channel();
    thread::spawn(move || {
        let mut display = DisplayDocument::default();
        while let Ok(mut job) = queue.recv() {
            for newer in queue.try_iter() {
                job.edits.extend(newer.edits);
                job.text = newer.text;
                job.revision = newer.revision;
            }
            display.apply(parser.update(&job.text, &job.edits));
            if results.send((job.revision, display.blocks().to_vec())).is_err() {
                return;
            }
            notify();
        }
    });
    (jobs, parsed)
}
