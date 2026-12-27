//! Times a full parse: `cargo run --release --example parse_time -- FILE COPIES`.

use std::time::Instant;

use plainleaf_core::{Parser, Text};
use plainleaf_markdown::MarkdownParser;

fn main() -> std::io::Result<()> {
    let mut args = std::env::args().skip(1);
    let source = std::fs::read_to_string(args.next().expect("a file"))?;
    let copies = args.next().and_then(|n| n.parse().ok()).unwrap_or(1);
    let text = Text::new(source.repeat(copies));
    let mut parser = MarkdownParser::default();
    for _ in 0..3 {
        let start = Instant::now();
        let change = parser.update(&text, &[]);
        println!(
            "{} KB, {} blocks changed, {:?}",
            text.len() / 1024,
            change.blocks.len(),
            start.elapsed()
        );
    }
    Ok(())
}
