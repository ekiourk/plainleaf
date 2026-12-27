use comrak::Options;

/// The Markdown features PlainLeaf supports, shared by display and export.
pub fn options() -> Options<'static> {
    let mut options = Options::default();
    let extension = &mut options.extension;
    extension.strikethrough = true;
    extension.table = true;
    extension.autolink = true;
    extension.tasklist = true;
    extension.footnotes = true;
    extension.alerts = true;
    extension.math_dollars = true;
    extension.math_dollars_block = true;
    extension.highlight = true;
    extension.shortcodes = true;
    extension.front_matter_delimiter = Some("---".into());
    options
}
