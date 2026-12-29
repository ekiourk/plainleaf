use std::{
    fs,
    io::Read,
    ops::Range,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use gpui::{RenderImage, SvgRenderer};
use image::{Frame, ImageReader};
use plainleaf_app::{
    background::{Background, Notify, State},
    parts::Parts,
};
use plainleaf_core::{Figure, Language, Palette, Token};
use smallvec::smallvec;

use crate::carry::{carry_over, shared};

const WORKERS: usize = 4;
const FIGURE_TIMEOUT: Duration = Duration::from_secs(5);
const IMAGE_TIMEOUT: Duration = Duration::from_secs(30);
const LARGEST_FILE: u64 = 50 * 1024 * 1024;
/// Larger images are scaled down to save graphics memory.
const LARGEST_SIDE: u32 = 2400;

/// A picture that is ready to paint, with its size at a text size of 16.
#[derive(Clone)]
pub struct Drawn {
    pub image: Arc<RenderImage>,
    pub width: f32,
    pub height: f32,
    /// The width before it was made to fit the page.
    pub natural_width: f32,
    /// How far it reaches below the baseline.
    pub depth: f32,
}

/// Something on the page that can be shown larger.
#[derive(Clone)]
pub struct Picture {
    pub drawn: Drawn,
    /// Set if it can be drawn again at any size.
    pub diagram: Option<Figure>,
}

/// Where an image comes from.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum ImageLocation {
    File(PathBuf),
    Remote(String),
}

impl ImageLocation {
    /// Resolves an image address against the document's folder.
    pub fn new(address: &str, folder: Option<&Path>) -> Option<Self> {
        if address.starts_with("https://") || address.starts_with("http://") {
            return Some(Self::Remote(address.to_owned()));
        }
        let path = address.strip_prefix("file://").unwrap_or(address);
        if path.is_empty() || path.contains("://") || path.starts_with("data:") {
            return None;
        }
        let path = PathBuf::from(percent_decoded(path));
        if path.is_absolute() {
            Some(Self::File(path))
        } else {
            Some(Self::File(folder?.join(path)))
        }
    }
}

pub fn percent_decoded(path: &str) -> String {
    let mut bytes = Vec::with_capacity(path.len());
    let mut rest = path.as_bytes();
    while let [first, tail @ ..] = rest {
        let code = tail
            .get(..2)
            .filter(|_| *first == b'%')
            .and_then(|digits| u8::from_str_radix(std::str::from_utf8(digits).ok()?, 16).ok());
        bytes.push(code.unwrap_or(*first));
        rest = if code.is_some() { &tail[2..] } else { tail };
    }
    String::from_utf8(bytes).unwrap_or_else(|_| path.to_owned())
}

type Tokens = Arc<Vec<(Range<usize>, Token)>>;

/// A figure, its colors, and its scale in hundredths.
type FigureKey = (Figure, Palette, u32);
pub type Figures = Background<FigureKey, Drawn>;
type Draw = Arc<dyn Fn(&FigureKey) -> Result<Drawn, String> + Send + Sync>;

/// Pictures and code colors, prepared in the background and cached.
pub struct Media {
    parts: Parts,
    figures: Figures,
    draw: Draw,
    notify: Notify,
    images: Background<ImageLocation, Drawn>,
    code: Background<(String, String), Tokens>,
    last_code: Option<(String, String, Tokens)>,
    last_diagram: Option<(String, Drawn)>,
    pub palette: Palette,
    pub load_remote_images: bool,
    pub show_line_numbers: bool,
    /// Counts changes to how things look.
    pub look: u64,
    /// Set when something asked for wasn't ready.
    pub was_pending: bool,
}

impl Media {
    pub fn new(parts: Parts, svg: SvgRenderer, palette: Palette, notify: Notify) -> Self {
        let (figures, highlighter) = (parts.figures.clone(), parts.highlighter.clone());
        let renderer = svg.clone();
        let draw: Draw = Arc::new(move |(figure, palette, scale): &FigureKey| {
            let svg = figures.render(figure, palette)?;
            let parsed =
                renderer.parse_svg(svg.markup.as_bytes()).map_err(|error| error.to_string())?;
            let image = renderer
                .render_parsed(&parsed, *scale as f32 / 100.0)
                .map_err(|error| error.to_string())?;
            let (width, height, depth) = (svg.width, svg.height, svg.depth);
            Ok(Drawn { image, width, height, natural_width: width, depth })
        });
        let work = draw.clone();
        let highlight = move |(language, code): &(String, String)| {
            Ok(Arc::new(highlighter.highlight(language, code)))
        };
        Self {
            parts,
            figures: Background::new(move |key| work(key), WORKERS, FIGURE_TIMEOUT, notify.clone()),
            draw,
            images: Background::new(
                move |location| load_image(location, &svg),
                WORKERS,
                IMAGE_TIMEOUT,
                notify.clone(),
            ),
            code: Background::new(highlight, WORKERS, FIGURE_TIMEOUT, notify.clone()),
            notify,
            last_code: None,
            last_diagram: None,
            palette,
            load_remote_images: false,
            show_line_numbers: true,
            look: 0,
            was_pending: false,
        }
    }

    pub fn figure(&mut self, figure: &Figure, scale: f32) -> State<Drawn> {
        let key = (figure.clone(), self.palette.clone(), (scale * 100.0) as u32);
        let state = self.figures.get(&key);
        self.was_pending |= matches!(state, State::Pending);
        let Figure::Diagram { source } = figure else { return state };
        match (&state, &self.last_diagram) {
            (State::Ready(drawn), _) => {
                self.last_diagram = Some((source.clone(), drawn.clone()));
                state
            }
            // Keep the previous version on screen while its source is edited.
            (State::Pending, Some((old, drawn))) => {
                let (head, tail) = shared(old, source);
                if (head + tail) * 2 > source.len() { State::Ready(drawn.clone()) } else { state }
            }
            _ => state,
        }
    }

    /// A separate cache for large figures, so their memory can be freed.
    pub fn large_figures(&self) -> Figures {
        let work = self.draw.clone();
        Background::new(move |key| work(key), 1, FIGURE_TIMEOUT, self.notify.clone())
    }

    /// An image, or `None` if it's remote and those are turned off.
    pub fn image(&mut self, location: &ImageLocation) -> Option<State<Drawn>> {
        let blocked = matches!(location, ImageLocation::Remote(_)) && !self.load_remote_images;
        if blocked {
            return None;
        }
        let state = self.images.get(location);
        self.was_pending |= matches!(state, State::Pending);
        Some(state)
    }

    pub fn languages(&self) -> Vec<Language> {
        self.parts.highlighter.languages()
    }

    pub fn tokens(&mut self, language: &str, code: &str) -> Tokens {
        if language.is_empty() || !self.parts.highlighter.supports(language) {
            return Tokens::default();
        }
        match self.code.get(&(language.to_owned(), code.to_owned())) {
            State::Ready(tokens) => {
                self.last_code = Some((language.to_owned(), code.to_owned(), tokens.clone()));
                tokens
            }
            State::Pending => {
                self.was_pending = true;
                match &self.last_code {
                    Some((last_language, old, tokens)) if last_language == language => {
                        Arc::new(carry_over(old, tokens, code))
                    }
                    _ => Tokens::default(),
                }
            }
            State::Failed(_) => Tokens::default(),
        }
    }
}

fn load_image(location: &ImageLocation, svg: &SvgRenderer) -> Result<Drawn, String> {
    let bytes = match location {
        ImageLocation::File(path) => {
            let size = fs::metadata(path).map_err(|error| error.to_string())?.len();
            if size > LARGEST_FILE {
                return Err("The image is larger than 50 MB.".into());
            }
            fs::read(path).map_err(|error| error.to_string())?
        }
        ImageLocation::Remote(address) => download(address)?,
    };
    decode(&bytes, svg)
}

fn download(address: &str) -> Result<Vec<u8>, String> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(IMAGE_TIMEOUT))
        .user_agent("PlainLeaf")
        .build()
        .into();
    let response = agent.get(address).call().map_err(|error| error.to_string())?;
    let mut bytes = vec![];
    response
        .into_body()
        .into_reader()
        .take(LARGEST_FILE)
        .read_to_end(&mut bytes)
        .map_err(|error| error.to_string())?;
    Ok(bytes)
}

fn decode(bytes: &[u8], svg: &SvgRenderer) -> Result<Drawn, String> {
    let start = &bytes[..bytes.len().min(1024)];
    if String::from_utf8_lossy(start).contains("<svg") {
        let parsed = svg.parse_svg(bytes).map_err(|error| error.to_string())?;
        let image = svg.render_parsed(&parsed, 1.0).map_err(|error| error.to_string())?;
        let size = image.size(0);
        // The renderer draws at twice the size to keep edges smooth.
        let half = |side: gpui::DevicePixels| i32::from(side) as f32 / 2.0;
        let (width, height) = (half(size.width), half(size.height));
        return Ok(Drawn { image, width, height, natural_width: width, depth: 0.0 });
    }
    let reader = ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|error| error.to_string())?;
    let decoded = reader.decode().map_err(|error| error.to_string())?;
    let (width, height) = (decoded.width() as f32, decoded.height() as f32);
    let decoded = if decoded.width().max(decoded.height()) > LARGEST_SIDE {
        decoded.thumbnail(LARGEST_SIDE, LARGEST_SIDE)
    } else {
        decoded
    };
    let mut pixels = decoded.into_rgba8();
    for pixel in pixels.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    let image = Arc::new(RenderImage::new(smallvec![Frame::new(pixels)]));
    Ok(Drawn { image, width, height, natural_width: width, depth: 0.0 })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn location(address: &str) -> Option<ImageLocation> {
        ImageLocation::new(address, Some(Path::new("/notes")))
    }

    #[test]
    fn relative_images_are_found_beside_the_document() {
        let expected = Path::new("/notes").join("a b.png");
        assert_eq!(location("a%20b.png"), Some(ImageLocation::File(expected)));
    }

    #[test]
    fn relative_images_need_a_saved_document() {
        assert_eq!(ImageLocation::new("a.png", None), None);
    }

    #[test]
    fn web_addresses_are_remote() {
        let address = "https://a.b/c.png";
        assert_eq!(location(address), Some(ImageLocation::Remote(address.into())));
    }

    #[test]
    fn other_schemes_are_not_loaded() {
        assert_eq!(location("ftp://a.b/c.png"), None);
        assert_eq!(location("data:image/png;base64,AAAA"), None);
    }
}
