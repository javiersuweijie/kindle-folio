// One fit-size grayscale page for a Kindle navigation gesture. Never scale
// the allocation with zoom. The final frame always comes from the originals.
use super::*;

pub(crate) struct Preview {
    page: Vec<u8>,
    position: Option<(i32, i32, i32)>,
}

// Draw simplified outlines during navigation. This avoids replaying the
// graphite grain and accumulating overlapping marker ink at every position.
fn silhouette(page: &mut [u8], item: &Item) {
    let marker = item.kind == "marker";
    let radius = if marker { 0.5 } else { item.brush.radius(0.55) };
    let r = (radius * item.size * K).round().clamp(1., 64.) as i32;
    let shade = match item.brush {
        Brush::Felt => item.gray.max(135),
        Brush::Pencil => item.gray.max(74),
        _ => item.gray,
    };
    let mut spans = [0; 65];
    for y in 0..=r {
        spans[y as usize] = ((r * r - y * y) as f32).sqrt().round() as i32;
    }
    let stamp = |page: &mut [u8], x: i32, y: i32| {
        for row in (y - r).max(0)..=(y + r).min(H - 1) {
            let half = spans[(row - y).unsigned_abs() as usize];
            let l = (x - half).max(0);
            let h = (x + half + 1).min(W);
            if l >= h {
                continue;
            }
            let strip = &mut page[(row * W + l) as usize..(row * W + h) as usize];
            if marker || item.brush == Brush::Felt {
                for p in strip {
                    *p = (*p).min(shade);
                }
            } else {
                strip.fill(shade);
            }
        }
    };
    let Some(&first) = item.points.first() else {
        return;
    };
    let mut prev = first;
    let bounds = SHEET.grow(r as f32 / K);
    if bounds.has(prev[0], prev[1]) {
        stamp(
            page,
            (prev[0] * K).round() as i32,
            (prev[1] * K).round() as i32,
        );
    }
    for &next in &item.points[1..] {
        if let Some((p, q)) = bounds.clip(prev, next) {
            let (dx, dy) = ((q[0] - p[0]) * K, (q[1] - p[1]) * K);
            let steps = (dx.abs().max(dy.abs()) / (r as f32 * 0.7).max(1.)).ceil() as i32;
            for i in 1..=steps {
                let t = i as f32 / steps as f32;
                stamp(
                    page,
                    (p[0] * K + dx * t).round() as i32,
                    (p[1] * K + dy * t).round() as i32,
                );
            }
        }
        prev = next;
    }
}

impl Preview {
    fn build(app: &mut App) -> Option<Self> {
        let mut page = Vec::new();
        page.try_reserve_exact((W * H) as usize).ok()?;
        let book = &app.books[app.idx];
        let g = &mut app.board;
        let hits = std::mem::take(&mut g.hits);
        let at = View::default();
        g.paper(book, app.pdf.as_ref(), at);
        let stroke = |o: &Item| matches!(o.kind.as_str(), "pen" | "marker");
        for item in book.page().visible().filter(|o| !stroke(o)) {
            g.ink(std::slice::from_ref(item), at);
        }
        g.hits = hits;
        // An imported PDF can have colored lines on white paper.
        page.extend(
            g.pix.data().chunks_exact(4).map(|px| {
                ((px[0] as u16 * 77 + px[1] as u16 * 150 + px[2] as u16 * 29) >> 8) as u8
            }),
        );
        for item in book.page().visible().filter(|o| stroke(o)) {
            silhouette(&mut page, item);
        }
        Some(Self {
            page,
            position: None,
        })
    }

    fn draw(&mut self, g: &mut Board, v: View, focus: bool, rail: Option<Area>) {
        let dx = (v.dx * K).round() as i32;
        let dy = (v.dy * K).round() as i32;
        let key = (dx, dy, (v.z * 100.).round() as i32);
        if self.position == Some(key) {
            return;
        }
        self.position = Some(key);
        let mut columns = [0usize; W as usize];
        let mut left = W as usize;
        let mut right = 0;
        for (x, col) in columns.iter_mut().enumerate() {
            let u = ((x as f32 + 0.5 - dx as f32) / v.z).floor() as i32;
            if (0..W).contains(&u) {
                left = left.min(x);
                right = x + 1;
                *col = u as usize;
            }
        }
        let top = if focus { 0 } else { (74. * K) as usize };
        let bottom = if focus {
            H as usize
        } else {
            (941. * K) as usize
        };
        let bar = if focus {
            a(680., 928., 50., 50.)
        } else {
            ui::BAR.grow(3.)
        };
        let area = a(0., top as f32 / K, 744., (bottom - top) as f32 / K);
        let w = W as usize;
        g.composite(area, 4, false, |gray| {
            let mut line = [BG; W as usize];
            let mut last = None;
            for y in top..bottom {
                let row = ((y as f32 + 0.5 - dy as f32) / v.z).floor() as i32;
                if last != Some(row) {
                    if (0..H).contains(&row) && left < right {
                        let i = row as usize * w;
                        let source = &self.page[i..i + w];
                        for (p, &x) in line[left..right].iter_mut().zip(&columns[left..right]) {
                            *p = source[x];
                        }
                    } else {
                        line.fill(BG);
                    }
                    last = Some(row);
                }
                let dst = &mut gray[y * w..(y + 1) * w];
                let on_row =
                    |r: Area| y >= (r.y * K) as usize && y < ((r.y + r.h) * K).ceil() as usize;
                if let Some(obstacle) = rail
                    .filter(|r| on_row(*r))
                    .or_else(|| on_row(bar).then_some(bar))
                {
                    let l = (obstacle.x * K) as usize;
                    let r = ((obstacle.x + obstacle.w) * K).ceil() as usize;
                    dst[..l].copy_from_slice(&line[..l]);
                    dst[r..].copy_from_slice(&line[r..]);
                } else {
                    dst.copy_from_slice(&line)
                }
            }
        });
    }
}

impl App {
    pub(crate) fn preview_zoom(&mut self) -> bool {
        if self.view.z <= 1.
            || self.focus
            || self.sel.is_some()
            || self.lasso.bounds().is_some()
            || !self.menu.is_empty()
            || !self.msg.is_empty()
            || !self.preview_pan()
        {
            return false;
        }
        let label = a(56., 945., 53., 40.);
        self.board.fill(label, BG);
        self.board.center(
            &format!("{:.0}%", self.view.z * 100.),
            82.,
            970.,
            15.,
            FONT,
            53,
        );
        self.board.publish_region(label, 4);
        true
    }
    pub(crate) fn preview_pan(&mut self) -> bool {
        if self.pan.is_none() {
            self.pan = Preview::build(self);
        }
        let rail = self
            .rail
            .area(self.b())
            .filter(|_| !self.focus)
            .map(|r| r.grow(4.));
        let Some(pan) = &mut self.pan else {
            return false;
        };
        pan.draw(&mut self.board, self.view, self.focus, rail);
        self.dirty = false;
        true
    }
}
