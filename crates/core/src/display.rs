use std::{ops::Range, sync::Arc};

/// A run of whole source lines shown as one unit. Offsets inside a block are
/// relative to its start, so a block stays valid when text before it changes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Block {
    pub kind: BlockKind,
    /// Source bytes, including the final line ending.
    pub len: usize,
    /// Enclosing quotes, list items and so on, outermost first.
    pub containers: Vec<Container>,
    /// Cover `0..len` in order, without gaps.
    pub spans: Vec<Span>,
    /// Whether a top-level construct starts here, so parsing can restart.
    pub top: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BlockKind {
    Blank,
    Paragraph,
    Heading(u8),
    /// The title line of a callout.
    CalloutTitle,
    Code {
        language: String,
        /// Source of the code itself, between the fences.
        body: Range<usize>,
    },
    Math {
        body: Range<usize>,
    },
    Table(Table),
    Rule,
    Html,
    /// The start of a collapsible section, with its summary.
    SectionStart {
        open: bool,
    },
    SectionEnd,
    FrontMatter,
    /// A link reference definition.
    Definition,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Container {
    Quote,
    Callout(Callout),
    /// `first` marks the block that carries the item's marker.
    Item {
        marker: Marker,
        first: bool,
    },
    Footnote {
        label: String,
        first: bool,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Callout {
    Note,
    Tip,
    Important,
    Warning,
    Caution,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Marker {
    Bullet,
    Number(usize),
    /// `at` is the offset of the character between the brackets.
    Task {
        checked: bool,
        at: usize,
    },
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Table {
    pub alignments: Vec<Align>,
    /// The first row is the header. Each cell is its content range.
    pub rows: Vec<Vec<Range<usize>>>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Align {
    #[default]
    Left,
    Center,
    Right,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Span {
    pub range: Range<usize>,
    pub kind: SpanKind,
    pub style: Style,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SpanKind {
    /// Shown exactly as written.
    Text,
    /// Structure drawn another way, such as `> ` or a table pipe. Never shown.
    Prefix,
    /// Syntax shown while the caret touches the given element.
    Marker(Range<usize>),
    /// A line ending that appears and hides together with its element's markers.
    MarkerBreak(Range<usize>),
    /// Trailing space, shown only up to the caret.
    Space,
    /// Shown as other text, such as an entity.
    Replaced(String),
    Object(Object),
    Break {
        hard: bool,
    },
    /// The line ending that closes the block.
    End,
}

/// Something drawn in place of its source.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Object {
    Image { url: String, alt: String },
    Math { tex: String, display: bool },
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Style {
    pub bold: bool,
    pub italic: bool,
    pub strike: bool,
    pub underline: bool,
    pub code: bool,
    pub highlight: bool,
    pub key: bool,
    pub superscript: bool,
    pub subscript: bool,
    pub link: Option<Arc<str>>,
}

/// Identifies a block for as long as its content is unchanged.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct BlockId(u64);

/// Replaces the blocks at `replaced`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    pub replaced: Range<usize>,
    pub blocks: Vec<Arc<Block>>,
}

impl Change {
    /// The smallest single replacement that turns `old` into `new`.
    pub fn between(old: &[Arc<Block>], new: &[Arc<Block>]) -> Self {
        let same = |(a, b): &(&Arc<Block>, &Arc<Block>)| Arc::ptr_eq(a, b) || a == b;
        let head = old.iter().zip(new).take_while(same).count();
        let tail = old[head..].iter().rev().zip(new[head..].iter().rev()).take_while(same).count();
        Self { replaced: head..old.len() - tail, blocks: new[head..new.len() - tail].to_vec() }
    }
}

/// All blocks of a document. Their lengths add up to the length of the text.
#[derive(Clone, Debug, Default)]
pub struct DisplayDocument {
    blocks: Vec<Arc<Block>>,
    ids: Vec<BlockId>,
    starts: Vec<usize>,
    next_id: u64,
    revision: u64,
}

impl DisplayDocument {
    pub fn new(blocks: Vec<Arc<Block>>) -> Self {
        let mut document = Self::default();
        document.apply(Change { replaced: 0..0, blocks });
        document
    }

    pub fn len(&self) -> usize {
        self.blocks.len()
    }

    pub fn is_empty(&self) -> bool {
        self.blocks.is_empty()
    }

    /// Changes whenever a block does.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn blocks(&self) -> &[Arc<Block>] {
        &self.blocks
    }

    pub fn block(&self, index: usize) -> &Arc<Block> {
        &self.blocks[index]
    }

    pub fn id(&self, index: usize) -> BlockId {
        self.ids[index]
    }

    /// Where the block sits in the document.
    pub fn range(&self, index: usize) -> Range<usize> {
        self.starts[index]..self.starts[index] + self.blocks[index].len
    }

    /// The block containing `offset`. The last block also owns the end.
    pub fn block_at(&self, offset: usize) -> usize {
        self.starts.partition_point(|&start| start <= offset).saturating_sub(1)
    }

    pub fn apply(&mut self, change: Change) {
        self.revision += 1;
        let first = change.replaced.start;
        let ids = change.blocks.iter().map(|_| {
            self.next_id += 1;
            BlockId(self.next_id)
        });
        self.ids.splice(change.replaced.clone(), ids);
        self.blocks.splice(change.replaced, change.blocks);
        let mut start = match first {
            0 => 0,
            _ => self.starts[first - 1] + self.blocks[first - 1].len,
        };
        self.starts.truncate(first);
        for block in &self.blocks[first..] {
            self.starts.push(start);
            start += block.len;
        }
    }

    /// Switches to `blocks`, keeping the ids of those that didn't change.
    pub fn reconcile(&mut self, blocks: Vec<Arc<Block>>) -> Change {
        let change = Change::between(&self.blocks, &blocks);
        if !change.replaced.is_empty() || !change.blocks.is_empty() {
            self.apply(change.clone());
        }
        // Equal blocks are shared with the parser instead of kept twice.
        self.blocks = blocks;
        change
    }

    /// Moves an offset out of structure the caret can't enter.
    pub fn caret_stop(&self, offset: usize, forward: bool) -> usize {
        if self.is_empty() {
            return offset;
        }
        let mut at = offset;
        loop {
            let index = self.block_at(at);
            let (start, spans) = (self.starts[index], &self.blocks[index].spans);
            let found = spans.iter().position(|span| span.range.contains(&(at - start)));
            let Some(found) = found.filter(|&found| spans[found].kind == SpanKind::Prefix) else {
                return at;
            };
            let prefix = start + spans[found].range.start..start + spans[found].range.end;
            let line_break = match found.checked_sub(1).map(|before| &spans[before]) {
                None => Some(prefix.start),
                Some(Span {
                    kind: SpanKind::Break { .. } | SpanKind::MarkerBreak(_),
                    range,
                    ..
                }) => Some(start + range.start),
                Some(_) => None,
            };
            at = match line_break {
                None if at == prefix.start => return at,
                _ if forward => return prefix.end,
                None => return prefix.start,
                Some(0) => return prefix.end,
                Some(line_break) if line_break < prefix.start => line_break,
                Some(_) => self.end_of_previous(index),
            };
        }
    }

    fn end_of_previous(&self, index: usize) -> usize {
        let range = self.range(index - 1);
        match self.blocks[index - 1].spans.last() {
            Some(Span { kind: SpanKind::End, range: end, .. }) => range.start + end.start,
            _ => range.end - 1,
        }
    }
}
