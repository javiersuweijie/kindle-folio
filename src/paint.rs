use super::*;
use fontdue::{Font, Metrics};
use std::collections::HashMap;
type GlyphBank = HashMap<(usize, char, u32), (Metrics, Vec<u8>)>;
use tiny_skia::{
    Color, FillRule, FilterQuality, LineCap, LineJoin, Paint, PathBuilder, Pixmap, PixmapPaint,
    Stroke, Transform,
};
include!(concat!(env!("OUT_DIR"), "/assets.rs"));
pub const K: f32 = 2.5;
pub const W: i32 = 1860;
pub const H: i32 = 2480;
pub const BLACK: u8 = 21;
pub const BG: u8 = 252;
pub const FONT: usize = 0;
pub const BOLD: usize = 1;
pub const HAND: usize = 2;
pub const HEAVY: usize = 3;
pub const ITALIC: usize = 4;
pub struct Board {
    pub pix: Pixmap,
    gray: Vec<u8>,
    pub(super) felt: FeltPass,
    fonts: Vec<Font>,
    glyphs: GlyphBank,
    glyph_bytes: usize,
    images: std::collections::HashMap<String, Pixmap>,
    pub hits: Vec<(Area, String)>,
}
fn paint(gray: u8) -> Paint<'static> {
    let mut p = Paint::default();
    p.set_color_rgba8(gray, gray, gray, 255);
    p.anti_alias = true;
    p
}
impl Board {
    pub fn new() -> Self {
        let mut images = std::collections::HashMap::new();
        for &(k, bytes) in PNG {
            images.insert(k.into(), Pixmap::decode_png(bytes).unwrap());
        }
        let fonts = [
            include_bytes!("../assets/dm.ttf").as_slice(),
            include_bytes!("../assets/bold.ttf"),
            include_bytes!("../assets/hand.ttf"),
            include_bytes!("../assets/heavy.ttf"),
        ]
        .iter()
        .map(|f| Font::from_bytes(*f, Default::default()).unwrap())
        .collect();
        let mut b = Self {
            pix: Pixmap::new(W as u32, H as u32).unwrap(),
            gray: vec![255; (W * H) as usize],
            felt: FeltPass::default(),
            fonts,
            glyphs: HashMap::new(),
            glyph_bytes: 0,
            images,
            hits: vec![],
        };
        b.clear(255);
        b
    }
    pub fn publish(&mut self, r: Area, fast: bool) {
        self.publish_region(r, if fast { 1 } else { 0 })
    }
    pub fn publish_region(&mut self, r: Area, mode: i32) {
        self.composite(r, mode, true, |_| {});
    }
    // A drag keeps the stationary scene in pix. Composite only the transient
    // moving layer into the output buffer, leaving the page intact underneath.
    pub fn composite(
        &mut self,
        r: Area,
        mode: i32,
        from_canvas: bool,
        overlay: impl FnOnce(&mut [u8]),
    ) {
        let x = ((r.x * K).floor() as i32).clamp(0, W);
        let y = ((r.y * K).floor() as i32).clamp(0, H);
        let x1 = (((r.x + r.w) * K).ceil() as i32).clamp(0, W);
        let y1 = (((r.y + r.h) * K).ceil() as i32).clamp(0, H);
        if x1 <= x || y1 <= y {
            return;
        }
        let rect = Rect {
            x,
            y,
            w: x1 - x,
            h: y1 - y,
        };
        if from_canvas {
            self.convert(rect);
        }
        overlay(&mut self.gray);
        panel::publish(&self.gray, W, H, rect);
        #[cfg(feature = "kindle")]
        device::publish(&self.gray, rect, mode);
        #[cfg(not(feature = "kindle"))]
        let _ = mode;
    }
    #[cfg(feature = "kindle")]
    pub fn grayscale(&mut self) -> &[u8] {
        self.convert(Rect {
            x: 0,
            y: 0,
            w: W,
            h: H,
        });
        &self.gray
    }
    fn convert(&mut self, rect: Rect) {
        for row in rect.y..rect.y + rect.h {
            let start = (row * W + rect.x) as usize;
            let end = start + rect.w as usize;
            for (out, c) in self.gray[start..end]
                .iter_mut()
                .zip(self.pix.data()[4 * start..4 * end].chunks_exact(4))
            {
                *out = if c[0] == c[1] && c[1] == c[2] {
                    c[0]
                } else {
                    ((c[0] as u16 * 77 + c[1] as u16 * 150 + c[2] as u16 * 29) >> 8) as u8
                };
            }
        }
    }
    pub fn preview_png(&self, path: &str) -> R<()> {
        image::save_buffer_with_format(
            path,
            &self.gray,
            W as u32,
            H as u32,
            image::ColorType::L8,
            image::ImageFormat::Png,
        )?;
        Ok(())
    }
    pub fn hit(&mut self, r: Area, action: impl Into<String>) {
        self.hits.push((r, action.into()))
    }
    pub fn clear(&mut self, g: u8) {
        self.hits.clear();
        self.pix.fill(Color::from_rgba8(g, g, g, 255))
    }
    pub fn fill(&mut self, r: Area, g: u8) {
        if let Some(rect) = tiny_skia::Rect::from_xywh(r.x * K, r.y * K, r.w * K, r.h * K) {
            self.pix
                .fill_rect(rect, &paint(g), Transform::identity(), None)
        }
    }
    pub fn round(&mut self, r: Area, rad: f32, g: u8, outline: f32) {
        let x = r.x;
        let y = r.y;
        let u = x + r.w;
        let v = y + r.h;
        let t = rad.min(r.w / 2.).min(r.h / 2.);
        let j = t * 0.44772;
        let mut b = PathBuilder::new();
        b.move_to(x + t, y);
        b.line_to(u - t, y);
        b.cubic_to(u - j, y, u, y + j, u, y + t);
        b.line_to(u, v - t);
        b.cubic_to(u, v - j, u - j, v, u - t, v);
        b.line_to(x + t, v);
        b.cubic_to(x + j, v, x, v - j, x, v - t);
        b.line_to(x, y + t);
        b.cubic_to(x, y + j, x + j, y, x + t, y);
        b.close();
        if let Some(path) = b.finish() {
            let tf = Transform::from_scale(K, K);
            if outline > 0. {
                self.pix.stroke_path(
                    &path,
                    &paint(g),
                    &Stroke {
                        width: outline,
                        ..Default::default()
                    },
                    tf,
                    None,
                )
            } else {
                self.pix
                    .fill_path(&path, &paint(g), FillRule::Winding, tf, None)
            }
        }
    }
    pub fn dot(&mut self, x: f32, y: f32, r: f32, c: u8) {
        if let Some(path) = PathBuilder::from_circle(x * K, y * K, r * K) {
            self.pix.fill_path(
                &path,
                &paint(c),
                FillRule::Winding,
                Transform::identity(),
                None,
            )
        }
    }
    pub fn line(&mut self, x: f32, y: f32, u: f32, v: f32, size: f32, g: u8) {
        if (x - u).abs() + (y - v).abs() < 0.02 {
            self.dot(x, y, size / 2., g);
            return;
        }
        let mut b = PathBuilder::new();
        b.move_to(x * K, y * K);
        b.line_to(u * K, v * K);
        if let Some(p) = b.finish() {
            self.pix.stroke_path(
                &p,
                &paint(g),
                &Stroke {
                    width: size * K,
                    line_cap: LineCap::Round,
                    line_join: LineJoin::Round,
                    ..Default::default()
                },
                Transform::identity(),
                None,
            )
        }
    }
    pub fn blit(dest: &mut Pixmap, src: &Pixmap, r: Area) {
        let tf = Transform::from_row(
            r.w * K / src.width() as f32,
            0.,
            0.,
            r.h * K / src.height() as f32,
            r.x * K,
            r.y * K,
        );
        dest.draw_pixmap(
            0,
            0,
            src.as_ref(),
            &PixmapPaint {
                quality: FilterQuality::Bilinear,
                ..Default::default()
            },
            tf,
            None,
        )
    }
    pub fn icon(&mut self, k: &str, x: f32, y: f32, s: f32, g: u8) {
        let key = format!("i-{k}");
        let tint = format!("{key}-{g}");
        if !self.images.contains_key(&tint) {
            let Some(mut p) = self.images.get(&key).cloned() else {
                return;
            };
            for px in p.data_mut().chunks_exact_mut(4) {
                let val = (px[3] as u16 * g as u16 / 255) as u8;
                px[..3].fill(val);
            }
            self.images.insert(tint.clone(), p);
        }
        Self::blit(
            &mut self.pix,
            &self.images[&tint],
            a(x - s / 2., y - s / 2., s, s),
        )
    }
    pub fn button(&mut self, k: &str, x: f32, y: f32, s: f32, g: u8, cmd: &str) {
        self.icon(k, x, y, s, g);
        self.hit(a(x - 23., y - 23., 46., 46.), cmd)
    }
    pub fn width(&self, t: &str, s: f32, f: usize) -> f32 {
        t.chars()
            .map(|c| glyphs::advance(&self.fonts[f % 4], c, s * K))
            .sum::<f32>()
            / K
    }
    pub fn fit(&self, t: &str, w: f32, s: f32, f: usize) -> String {
        let mut out = String::new();
        let mut len = 0.;
        for c in t.chars() {
            let dw = glyphs::advance(&self.fonts[f % 4], c, s * K) / K;
            if len + dw > w {
                while !out.is_empty() && len + s > w {
                    len -= glyphs::advance(&self.fonts[f % 4], out.pop().unwrap(), s * K) / K
                }
                out.push('…');
                break;
            }
            len += dw;
            out.push(c)
        }
        out
    }
    pub fn text(&mut self, t: &str, x: f32, y: f32, s: f32, f: usize, g: u8) -> f32 {
        let mut xx = x * K;
        let yy = (y * K).round() as i32;
        let pixels = self.pix.data_mut();
        let face = &self.fonts[f % 4];
        for ch in t.chars() {
            if xx > W as f32 {
                break;
            }
            let size = (s * K).clamp(1., 600.);
            if self.glyph_bytes > 2 * 1024 * 1024 || self.glyphs.len() >= 2048 {
                self.glyphs.clear();
                self.glyph_bytes = 0;
            }
            let (m, b) = self
                .glyphs
                .entry((f, ch, size.to_bits()))
                .or_insert_with(|| {
                    let glyph = glyphs::render(face, ch, size, matches!(f % 4, BOLD | HEAVY));
                    self.glyph_bytes += glyph.1.len();
                    glyph
                });
            let start = xx.round() as i32 + m.xmin;
            let top = yy - m.height as i32 - m.ymin;
            for row in 0..m.height {
                let py = top + row as i32;
                if !(0..H).contains(&py) {
                    continue;
                }
                for col in 0..m.width {
                    let px = start
                        + col as i32
                        + if f >= ITALIC {
                            ((yy - py) as f32 * 0.18).round() as i32
                        } else {
                            0
                        };
                    if !(0..W).contains(&px) {
                        continue;
                    }
                    let alpha = b[row * m.width + col] as u16;
                    if alpha == 0 {
                        continue;
                    }
                    let k = ((py * W + px) * 4) as usize;
                    let c =
                        ((pixels[k] as u16 * (255 - alpha) + g as u16 * alpha + 127) / 255) as u8;
                    pixels[k..k + 3].fill(c);
                }
            }
            xx += m.advance_width
        }
        xx / K
    }
    pub fn center(&mut self, t: &str, x: f32, base: f32, s: f32, f: usize, g: u8) {
        let w = self.width(t, s, f);
        self.text(t, x - w / 2., base, s, f, g);
    }
    pub fn wrap(&self, t: &str, w: f32, s: f32, f: usize) -> Vec<String> {
        let mut lines = vec![];
        for paragraph in t.split('\n') {
            let mut line = String::new();
            let mut len = 0.;
            for word in paragraph.split_inclusive(' ') {
                let width = self.width(word, s, f);
                if len + width > w && !line.is_empty() {
                    lines.push(std::mem::take(&mut line));
                    len = 0.;
                }
                for ch in word.chars() {
                    let dw = glyphs::advance(&self.fonts[f % 4], ch, s * K) / K;
                    if len + dw > w && !line.is_empty() {
                        lines.push(std::mem::take(&mut line));
                        len = 0.;
                    }
                    line.push(ch);
                    len += dw;
                }
            }
            lines.push(line)
        }
        lines
    }
    pub fn segment(&mut self, v: View, p: Pt, q: Pt, o: &Item, first: bool) -> Area {
        if !o.brush.plain() {
            return self.styled_segment(v, p, q, o, first);
        }
        let (x, y) = v.to(p[0], p[1]);
        let (u, w) = v.to(q[0], q[1]);
        let size = o.size
            * v.z
            * (if o.kind == "pen" {
                0.58 + 0.42 * (p[2] + q[2])
            } else {
                1.
            });
        // The live stroke and saved page share the same round-ended segments.
        // Clip the small brush footprint instead of allocating a vector path for
        // every sample. Very long jumps take the vector renderer's clipped path.
        let marker = o.kind == "marker";
        if (x - u).abs() * (y - w).abs() > 500. && !marker {
            self.line(x, y, u, w, size, o.gray);
        } else {
            self.brush(
                (x * K, y * K),
                (u * K, w * K),
                size * K * 0.5,
                o.gray,
                marker,
            );
        }
        Area::between(x, y, u, w).grow(size * 0.5 + 1.)
    }
    fn brush(&mut self, (x, y): (f32, f32), (u, v): (f32, f32), radius: f32, g: u8, marker: bool) {
        let (dx, dy) = (u - x, v - y);
        let inv = 1.0 / (dx * dx + dy * dy).max(0.0001);
        let r = radius + 0.5;
        let l = (x.min(u) - r).floor().max(0.) as i32;
        let right = (x.max(u) + r).ceil().min(W as f32) as i32;
        let top = (y.min(v) - r).floor().max(0.) as i32;
        let bottom = (y.max(v) + r).ceil().min(H as f32) as i32;
        if l >= right || top >= bottom {
            return;
        }
        let data = self.pix.data_mut();
        for j in top..bottom {
            let a = j as f32 + 0.5 - y;
            let row = &mut data[((j * W + l) * 4) as usize..((j * W + right) * 4) as usize];
            for (k, c) in row.chunks_exact_mut(4).enumerate() {
                let b = (k as i32 + l) as f32 + 0.5 - x;
                let t = ((b * dx + a * dy) * inv).clamp(0., 1.);
                let (fx, fy) = (b - dx * t, a - dy * t);
                let d2 = fx * fx + fy * fy;
                if d2 >= r * r {
                    continue;
                }
                if !marker && r >= 1. && d2 <= (r - 1.) * (r - 1.) {
                    c.copy_from_slice(&[g, g, g, 255]);
                } else {
                    let alpha = ((r - d2.sqrt()).min(1.) * 255. + 0.5) as u32;
                    let a0 = c[3] as u32;
                    for v in &mut c[..3] {
                        let old = *v as u32;
                        let mut color = g as u32;
                        if marker {
                            color = color.min(old + ((255 - a0) * color + 127) / 255);
                        }
                        *v = ((old * (255 - alpha) + color * alpha + 127) / 255) as u8;
                    }
                    c[3] = (alpha + (a0 * (255 - alpha) + 127) / 255) as u8;
                }
            }
        }
    }
    pub fn ink(&mut self, items: &[Item], v: View) {
        for o in items {
            let r = v.rect(o.rect);
            let (x, y, z) = (r.x, r.y, v.z);
            let s = o.size * z;
            let c = o.gray;
            if !r
                .grow(s.max(o.footprint() * z) + 10.)
                .intersects(a(0., 0., 744., 992.))
            {
                continue;
            }
            match o.kind.as_str() {
                "art" => {
                    if let Some(pic) = self.images.get(&o.text) {
                        Self::blit(&mut self.pix, pic, r)
                    }
                }
                "pen" | "marker" => {
                    if o.points.len() == 1 {
                        self.segment(v, o.points[0], o.points[0], o, true);
                    } else {
                        for (i, pair) in o.points.windows(2).enumerate() {
                            self.segment(v, pair[0], pair[1], o, i == 0);
                        }
                    }
                }
                "box" => self.round(r, 3. * z, c, s),
                "circle" => {
                    if let Some(box_) = tiny_skia::Rect::from_xywh(x * K, y * K, r.w * K, r.h * K) {
                        let Some(p) = PathBuilder::from_oval(box_) else {
                            continue;
                        };
                        self.pix.stroke_path(
                            &p,
                            &paint(c),
                            &Stroke {
                                width: s * K,
                                ..Default::default()
                            },
                            Transform::identity(),
                            None,
                        )
                    }
                }
                "arrow" | "line" if o.points.len() > 1 => {
                    let (a, b) = v.to(o.points[0][0], o.points[0][1]);
                    let (u, w) = v.to(o.points[1][0], o.points[1][1]);
                    self.line(a, b, u, w, s, c);
                    if o.kind == "arrow" {
                        let angle = (w - b).atan2(u - a);
                        for delta in [-0.48, 0.48] {
                            self.line(
                                u,
                                w,
                                u - 17. * z * (angle + delta).cos(),
                                w - 17. * z * (angle + delta).sin(),
                                s,
                                c,
                            )
                        }
                    }
                }
                "task" => {
                    self.round(a(x, y + 12. * z, 20. * z, 20. * z), 0.6 * z, c, 1.85 * z);
                    let t = self.fit(&o.text, r.w - 36. * z, s, HAND);
                    let end = self.text(
                        &t,
                        x + 38. * z,
                        y + 30. * z,
                        s,
                        HAND,
                        if o.done { 92 } else { c },
                    );
                    if o.done {
                        self.line(x + 2. * z, y + 19. * z, x + 10. * z, y + 28. * z, 3. * z, c);
                        self.line(x + 10. * z, y + 28. * z, x + 28. * z, y + 5. * z, 3. * z, c);
                        self.line(
                            x + 35. * z,
                            y + 25. * z,
                            end + 7. * z,
                            y + 20. * z,
                            1.6 * z,
                            75,
                        );
                    }
                }
                "link" => {
                    self.icon("link-2", x + 10. * z, y + 15. * z, 20. * z, c);
                    let title = o.text.split_once('|').map(|p| p.1).unwrap_or(&o.text);
                    let title = self.fit(title, r.w - 30. * z, s, FONT);
                    let end = self.text(&title, x + 26. * z, y + 21. * z, s, FONT, c);
                    self.line(x + 26. * z, y + 25. * z, end, y + 25. * z, z, c);
                }
                _ => {
                    let f = if o.kind == "heading" { HEAVY } else { FONT };
                    for (i, line) in self.wrap(&o.text, r.w, s, f).iter().enumerate() {
                        self.text(line, x, y + s * (1. + 1.34 * i as f32), s, f, c);
                    }
                }
            }
        }
    }
    // Mask only the dirty rectangle while writing. A full repaint uses the
    // same pixel-aligned edge after drawing paper, strokes and shapes.
    pub fn mat(&mut self, v: View, dirty: Area) {
        if v.z >= 1. {
            return;
        }
        let page = v.rect(SHEET);
        let (left, top) = (page.x, page.y);
        let (right, bottom) = (page.x + page.w, page.y + page.h);
        if page.has(dirty.x, dirty.y) && page.has(dirty.x + dirty.w, dirty.y + dirty.h) {
            return;
        }
        let mut strip = |x: f32, y: f32, u: f32, w: f32, gray: u8| {
            let x = (x * K).round().max((dirty.x * K).floor());
            let y = (y * K).round().max((dirty.y * K).floor());
            let u = (u * K).round().min(((dirty.x + dirty.w) * K).ceil());
            let w = (w * K).round().min(((dirty.y + dirty.h) * K).ceil());
            if u > x && w > y {
                self.fill(a(x / K, y / K, (u - x) / K, (w - y) / K), gray)
            }
        };
        let edge = 0.8;
        strip(0., 0., left, SHEET.h, 221);
        strip(right, 0., SHEET.w, SHEET.h, 221);
        strip(left, 0., right, top, 221);
        strip(left, bottom, right, SHEET.h, 221);
        strip(left - edge, top, left, bottom, 137);
        strip(right, top, right + edge, bottom, 137);
        strip(left - edge, top - edge, right + edge, top, 137);
        strip(left - edge, bottom, right + edge, bottom + edge, 137);
    }
    pub fn page(&mut self, b: &Book, pdf: Option<&pdf::Paper>, v: View) {
        self.paper(b, pdf, v);
        b.page().paint(self, v);
        if !b.is_pdf() {
            self.mat(v, SHEET)
        }
    }
    pub fn paper(&mut self, b: &Book, pdf: Option<&pdf::Paper>, v: View) {
        self.clear(BG);
        if let Some(p) = pdf {
            // Hayro already rasterizes an opaque page at the panel's fit
            // resolution. Snap its origin to the closest physical pixel so
            // we can copy complete rows without resampling text or diagrams.
            let r = v.rect(p.area);
            let x = (r.x * K).round() as i32;
            let y = (r.y * K).round() as i32;
            let w = p.pix.width() as i32;
            let h = p.pix.height() as i32;
            if v.z == 1. && x >= 0 && y >= 0 && x + w <= W && y + h <= H {
                let stride = W as usize * 4;
                let start = ((y * W + x) * 4) as usize;
                for (dst, src) in self.pix.data_mut()[start..]
                    .chunks_mut(stride)
                    .zip(p.pix.data().chunks_exact(w as usize * 4))
                {
                    dst[..src.len()].copy_from_slice(src);
                }
            } else {
                Self::blit(&mut self.pix, &p.pix, r)
            }
        } else if !b.is_pdf() {
            let pitch = match b.paper.as_str() {
                "lines" => 36.,
                "grid" => 26.,
                _ => 21.,
            } * v.z;
            let mut y = (v.dy + 85. * v.z).rem_euclid(pitch);
            while y < 993. {
                if b.paper == "dots" {
                    let mut x = (v.dx + 11. * v.z).rem_euclid(pitch);
                    while x < 745. {
                        let pt = (x * K, y * K);
                        self.brush(pt, pt, 1.12 * K * v.z.sqrt(), 204, false);
                        x += pitch;
                    }
                }
                if b.paper == "lines" || b.paper == "grid" {
                    self.fill(a(0., y, 744., 0.75), 210);
                }
                y += pitch;
            }
            if b.paper == "grid" {
                let mut x = v.dx.rem_euclid(pitch);
                while x < 745. {
                    self.fill(a(x, 0., 0.75, 992.), 210);
                    x += pitch;
                }
            }
        }
    }
}
