use std::sync::Arc;

use plainleaf_core::{Exporter, FigureRenderer, Highlighter};

use crate::buffer::ParserFactory;

/// The replaceable parts, chosen once when the program starts.
#[derive(Clone)]
pub struct Parts {
    pub parser: ParserFactory,
    pub highlighter: Arc<dyn Highlighter>,
    pub figures: Arc<dyn FigureRenderer>,
    pub exporter: Arc<dyn Exporter>,
}
