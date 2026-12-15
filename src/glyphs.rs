// Fontdue eagerly parses the outlines of a whole font. Keep the small primary
// fonts there, and read the large CJK face directly from read-only program
// data. Only rasterized characters enter Board's bounded bitmap cache.
use fontdue::{Font, Metrics};
use std::sync::OnceLock;
use tiny_skia::{FillRule, Paint, PathBuilder, Pixmap, Stroke, Transform};
use ttf_parser::{Face, GlyphId, OutlineBuilder};

type Fallback = (&'static Face<'static>, GlyphId);
fn fallback(primary: &Font, ch: char) -> Option<Fallback> {
    if ch.is_ascii() || primary.lookup_glyph_index(ch) != 0 {
        return None;
    }
    static SANS: OnceLock<Option<Face<'static>>> = OnceLock::new();
    if (ch as u32) < 0x3000 {
        if let Some(face) =
            SANS.get_or_init(|| Face::parse(include_bytes!("../assets/noto-sans.ttf"), 0).ok())
        {
            if let Some(id) = face.glyph_index(ch) {
                return Some((face, id));
            }
        }
    }
    static SYMBOLS: OnceLock<Option<Face<'static>>> = OnceLock::new();
    if matches!(ch as u32,0x2300..=0x27ff | 0x2b00..=0x2bff) {
        if let Some(face) = SYMBOLS
            .get_or_init(|| Face::parse(include_bytes!("../assets/noto-symbols.ttf"), 0).ok())
        {
            if let Some(id) = face.glyph_index(ch) {
                return Some((face, id));
            }
        }
    }
    static FACE: OnceLock<Option<Face<'static>>> = OnceLock::new();
    let face = FACE
        .get_or_init(|| Face::parse(include_bytes!("../assets/noto-cjk.otf"), 0).ok())
        .as_ref()?;
    Some((face, face.glyph_index(ch)?))
}

fn width((face, id): Fallback, size: f32) -> f32 {
    let units = face.units_per_em();
    face.glyph_hor_advance(id).unwrap_or(units) as f32 * size / units as f32
}

pub fn advance(primary: &Font, ch: char, size: f32) -> f32 {
    match fallback(primary, ch) {
        Some(pair) => width(pair, size),
        None => primary.metrics(ch, size).advance_width,
    }
}

struct Outline(PathBuilder);
impl OutlineBuilder for Outline {
    fn move_to(&mut self, x: f32, y: f32) {
        self.0.move_to(x, -y)
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.0.line_to(x, -y)
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        self.0.quad_to(x1, -y1, x, -y)
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        self.0.cubic_to(x1, -y1, x2, -y2, x, -y)
    }
    fn close(&mut self) {
        self.0.close()
    }
}

pub fn render(primary: &Font, ch: char, size: f32, bold: bool) -> (Metrics, Vec<u8>) {
    let Some((face, id)) = fallback(primary, ch) else {
        return primary.rasterize(ch, size);
    };
    let mut metrics = Metrics {
        advance_width: width((face, id), size),
        ..Default::default()
    };
    let mut outline = Outline(PathBuilder::new());
    let Some(bounds) = face.outline_glyph(id, &mut outline) else {
        return (metrics, vec![]);
    };
    let Some(path) = outline.0.finish() else {
        return (metrics, vec![]);
    };
    let scale = size / face.units_per_em() as f32;
    let pad = if bold {
        (size * 0.012).ceil() as i32 + 1
    } else {
        1
    };
    let left = (bounds.x_min as f32 * scale).floor() as i32 - pad;
    let right = (bounds.x_max as f32 * scale).ceil() as i32 + pad;
    let bottom = (bounds.y_min as f32 * scale).floor() as i32 - pad;
    let top = (bounds.y_max as f32 * scale).ceil() as i32 + pad;
    let Some(mut pix) = Pixmap::new((right - left) as u32, (top - bottom) as u32) else {
        return (metrics, vec![]);
    };
    let transform = Transform::from_row(scale, 0., 0., scale, -(left as f32), top as f32);
    let paint = Paint {
        anti_alias: true,
        ..Default::default()
    };
    pix.fill_path(&path, &paint, FillRule::Winding, transform, None);
    if bold {
        let stroke = Stroke {
            width: face.units_per_em() as f32 * 0.021,
            line_join: tiny_skia::LineJoin::Round,
            ..Default::default()
        };
        pix.stroke_path(&path, &paint, &stroke, transform, None);
    }
    metrics.xmin = left;
    metrics.ymin = bottom;
    metrics.width = pix.width() as usize;
    metrics.height = pix.height() as usize;
    (metrics, pix.data().chunks_exact(4).map(|p| p[3]).collect())
}
