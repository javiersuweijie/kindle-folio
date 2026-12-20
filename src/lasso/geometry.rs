// A lasso is a closed even-odd polygon in page coordinates. Split actual
// strokes where they cross it, so a small loop cannot move or send a whole
// line of writing. Interpolate pressure at both sides of every cut.
use super::*;
type XY = (f32, f32);
type Edge = (XY, XY);
fn xy(p: Pt) -> XY {
    (p[0], p[1])
}
fn sub(a: XY, b: XY) -> XY {
    (a.0 - b.0, a.1 - b.1)
}
fn cross(a: XY, b: XY) -> f32 {
    a.0 * b.1 - a.1 * b.0
}
fn lerp(p: Pt, q: Pt, t: f32) -> Pt {
    if t == 0. {
        return p;
    }
    if t == 1. {
        return q;
    }
    std::array::from_fn(|i| p[i] + (q[i] - p[i]) * t)
}

fn visible_rect(board: &Board, o: &Item) -> Area {
    if !matches!(o.kind.as_str(), "text" | "heading") {
        return o.rect;
    }
    // Text tools reserve an editing column that may extend to the page edge.
    // Select the rendered lines, leaving that invisible space out of the crop.
    let f = if o.kind == "heading" { HEAVY } else { FONT };
    let lines = board.wrap(&o.text, o.rect.w, o.size, f);
    let w = lines
        .iter()
        .map(|line| board.width(line.trim_end(), o.size, f))
        .fold(0., f32::max);
    a(o.rect.x, o.rect.y, w, o.size * 1.34 * lines.len() as f32)
}
const ROWS: usize = 64;
struct Fence {
    rect: Area,
    edges: Vec<Edge>,
    rows: [Vec<usize>; ROWS],
}
impl Fence {
    fn row(&self, y: f32) -> usize {
        (((y - self.rect.y) * ROWS as f32 / self.rect.h) as usize).min(ROWS - 1)
    }
    fn new(trace: &Item) -> Self {
        let mut f = Self {
            rect: trace.rect,
            edges: Vec::new(),
            rows: std::array::from_fn(|_| Vec::new()),
        };
        let mut prev = xy(trace.points[trace.points.len() - 1]);
        for &p in &trace.points {
            let pt = xy(p);
            if prev != pt {
                let index = f.edges.len();
                f.edges.push((prev, pt));
                for row in f.row(prev.1.min(pt.1))..=f.row(prev.1.max(pt.1)) {
                    f.rows[row].push(index)
                }
            }
            prev = pt;
        }
        f
    }
    fn inside(&self, (x, y): XY) -> bool {
        if !self.rect.has(x, y) {
            return false;
        }
        let mut inside = false;
        for &idx in &self.rows[self.row(y)] {
            let ((x0, y0), (x1, y1)) = self.edges[idx];
            if (y0 > y) != (y1 > y) && x < (x1 - x0) * (y - y0) / (y1 - y0) + x0 {
                inside = !inside;
            }
        }
        inside
    }
    fn crossings(&self, p: XY, q: XY, ts: &mut Vec<f32>) {
        ts.clear();
        ts.push(0.);
        let direction = sub(q, p);
        let seg = Area::between(p.0, p.1, q.0, q.1);
        if self.rect.intersects(seg) {
            let first = self.row(seg.y);
            let last = self.row(seg.y + seg.h);
            for row in first..=last {
                for &idx in &self.rows[row] {
                    let (a, b) = self.edges[idx];
                    if row != first && self.row(a.1.min(b.1)) < row {
                        continue;
                    }
                    if seg.x > a.0.max(b.0) || seg.x + seg.w < a.0.min(b.0) {
                        continue;
                    }
                    let edge = sub(b, a);
                    let denom = cross(direction, edge);
                    if denom.abs() < 1e-8 {
                        continue;
                    }
                    let t = cross(sub(a, p), edge) / denom;
                    let u = cross(sub(a, p), direction) / denom;
                    if t > 0. && t < 1. && (0.0..=1.0).contains(&u) {
                        ts.push(t);
                    }
                }
            }
        }
        ts.push(1.);
        ts.sort_unstable_by(f32::total_cmp);
        ts.dedup_by(|a, b| (*a - *b).abs() < 1e-6);
    }
    fn encloses_segment(&self, a: XY, b: XY) -> bool {
        if !self.inside(a) || !self.inside(b) {
            return false;
        }
        let mut ts = Vec::new();
        self.crossings(a, b, &mut ts);
        ts.len() == 2
    }
    fn encloses(&self, o: &Item, r: Area) -> bool {
        let Area { x, y, w, h } = r;
        if o.kind == "circle" && w > 0. && h > 0. {
            // Map the oval to a unit circle. The loop can follow its outline
            // without including the empty corners of the bounding box.
            let norm = |(u, v): XY| ((u - x) * 2. / w - 1., (v - y) * 2. / h - 1.);
            return self.inside((x + w / 2., y + h / 2.))
                && self.edges.iter().all(|&(a, b)| {
                    let p = norm(a);
                    let d = sub(norm(b), p);
                    let denom = d.0 * d.0 + d.1 * d.1;
                    let t = (-(p.0 * d.0 + p.1 * d.1) / denom.max(f32::MIN_POSITIVE)).clamp(0., 1.);
                    (p.0 + t * d.0).hypot(p.1 + t * d.1) >= 1.
                });
        }
        if matches!(o.kind.as_str(), "line" | "arrow") && o.points.len() >= 2 {
            let (a, b) = (xy(o.points[0]), xy(o.points[1]));
            if !self.encloses_segment(a, b) {
                return false;
            }
            let angle = (b.1 - a.1).atan2(b.0 - a.0);
            return o.kind == "line"
                || [-0.48, 0.48].iter().all(|d| {
                    self.encloses_segment(
                        b,
                        (b.0 - 17. * (angle + d).cos(), b.1 - 17. * (angle + d).sin()),
                    )
                });
        }
        let corners = [(x, y), (x + w, y), (x + w, y + h), (x, y + h), (x, y)];
        corners
            .windows(2)
            .all(|pair| self.encloses_segment(pair[0], pair[1]))
    }
    fn cut(&self, board: &Board, o: &Item, idx: usize) -> Option<Part> {
        if !self.rect.intersects(o.rect) {
            return None;
        }
        let mut part = Part {
            idx,
            inside: Vec::new(),
            outside: Vec::new(),
        };
        if !matches!(o.kind.as_str(), "pen" | "marker") {
            // Other objects are indivisible. Select only enclosed objects.
            if !self.encloses(o, visible_rect(board, o)) {
                return None;
            }
            part.inside.push(o.clone());
        } else if o.points.len() == 1 {
            if !self.inside(xy(o.points[0])) {
                return None;
            }
            part.inside.push(o.clone());
        } else {
            let mut ts = Vec::new();
            let mut last = None;
            for pts in o.points.windows(2) {
                let (p, q) = (pts[0], pts[1]);
                self.crossings(xy(p), xy(q), &mut ts);
                for t in ts.windows(2) {
                    let inside = self.inside(xy(lerp(p, q, (t[0] + t[1]) * 0.5)));
                    let target = if inside {
                        &mut part.inside
                    } else {
                        &mut part.outside
                    };
                    if last != Some(inside) {
                        let mut piece = Item::at(&o.kind, Area::default(), "", o.size);
                        piece.gray = o.gray;
                        piece.brush = o.brush;
                        piece.add(lerp(p, q, t[0]));
                        target.push(piece);
                        last = Some(inside);
                    }
                    target.last_mut()?.add(lerp(p, q, t[1]));
                }
            }
        }
        (!part.inside.is_empty()).then_some(part)
    }
}

struct Part {
    idx: usize,
    inside: Vec<Item>,
    outside: Vec<Item>,
}
pub(super) struct Group {
    parts: Vec<Part>,
    pub bounds: Area,
}
impl Group {
    pub(super) fn pasted(start: usize, items: &[Item], bounds: Area) -> Self {
        let parts = items
            .iter()
            .enumerate()
            .map(|(j, item)| Part {
                idx: start + j,
                inside: vec![item.clone()],
                outside: vec![],
            })
            .collect();
        Self { parts, bounds }
    }
    pub fn select(board: &Board, items: &[Item], trace: &Item) -> Option<Self> {
        if trace.points.len() < 3 || trace.rect.w < 1. || trace.rect.h < 1. {
            return None;
        }
        let f = Fence::new(trace);
        let parts: Vec<_> = items
            .iter()
            .enumerate()
            .filter_map(|(idx, o)| f.cut(board, o, idx))
            .collect();
        let bounds = parts
            .iter()
            .flat_map(|p| &p.inside)
            .map(|o| {
                let radius = match o.kind.as_str() {
                    "pen" => o.footprint(),
                    "marker" | "box" | "circle" | "line" => o.size.max(1.) * 0.75,
                    "arrow" => 17.,
                    _ => 0.,
                };
                visible_rect(board, o).grow(radius)
            })
            .reduce(union)?;
        Some(Self { parts, bounds })
    }
    pub fn selected(&self) -> impl Iterator<Item = &Item> {
        self.parts.iter().flat_map(|p| &p.inside)
    }
    // Leave unselected pixels in place while previewing a move. The actual
    // notebook is untouched until pen-up, even if the gesture is interrupted.
    pub fn background(&self, board: &mut Board, items: &[Item], view: View) {
        let mut start = 0;
        for part in &self.parts {
            board.ink(&items[start..part.idx], view);
            board.ink(&part.outside, view);
            start = part.idx + 1;
        }
        board.ink(&items[start..], view);
    }
    pub fn foreground(&self, board: &mut Board, view: View) {
        for part in &self.parts {
            board.ink(&part.inside, view);
        }
    }
    // A single undo must recover the *unsplit* original strokes. Never write
    // intermediate slices into the model as the lasso is being drawn.
    pub fn apply(
        &mut self,
        items: &mut Vec<Item>,
        movement: Option<XY>,
        replacement: Option<Item>,
    ) {
        let mut src = std::mem::take(items).into_iter().enumerate().peekable();
        let mut moved = Vec::new();
        let mut insert_at = 0;
        for mut part in std::mem::take(&mut self.parts) {
            while src.peek().is_some_and(|(i, _)| *i < part.idx) {
                if let Some((_, o)) = src.next() {
                    items.push(o)
                }
            }
            src.next();
            items.append(&mut part.outside);
            insert_at = items.len();
            if let Some((dx, dy)) = movement {
                for mut o in part.inside {
                    o.shift(dx, dy);
                    moved.push(Part {
                        idx: items.len(),
                        inside: vec![o.clone()],
                        outside: vec![],
                    });
                    items.push(o)
                }
            }
        }
        items.extend(src.map(|(_, o)| o));
        if let Some(text) = replacement {
            items.insert(insert_at, text);
        }
        if let Some((dx, dy)) = movement {
            self.bounds.x += dx;
            self.bounds.y += dy;
            self.parts = moved;
        }
    }
}
