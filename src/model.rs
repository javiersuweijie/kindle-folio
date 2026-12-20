use super::*;
use serde::{Deserialize, Serialize};
#[derive(Debug, Clone, Copy, Default, Deserialize, Serialize, PartialEq)]
pub struct Area {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}
pub const SHEET: Area = Area {
    x: 0.,
    y: 0.,
    w: W as f32 / K,
    h: H as f32 / K,
};
pub fn a(x: f32, y: f32, w: f32, h: f32) -> Area {
    Area { x, y, w, h }
}
pub fn union(p: Area, q: Area) -> Area {
    let (x, y) = (p.x.min(q.x), p.y.min(q.y));
    a(
        x,
        y,
        (p.x + p.w).max(q.x + q.w) - x,
        (p.y + p.h).max(q.y + q.h) - y,
    )
}

impl Area {
    pub fn has(self, x: f32, y: f32) -> bool {
        x >= self.x && y >= self.y && x <= self.x + self.w && y <= self.y + self.h
    }
    // Clip the centerline, including oblique exits and re-entry. A stroke
    // outside the sheet must never turn into a line running along its edge.
    pub fn clip(self, p: Pt, q: Pt) -> Option<(Pt, Pt)> {
        let (mut lo, mut hi) = (0f32, 1f32);
        for (i, min, max) in [(0, self.x, self.x + self.w), (1, self.y, self.y + self.h)] {
            let d = q[i] - p[i];
            if d == 0. {
                if p[i] < min || p[i] > max {
                    return None;
                }
                continue;
            }
            let (a, b) = ((min - p[i]) / d, (max - p[i]) / d);
            lo = lo.max(a.min(b));
            hi = hi.min(a.max(b));
            if lo > hi {
                return None;
            }
        }
        let at = |t: f32| {
            let mut pt: Pt = if t == 0. {
                p
            } else if t == 1. {
                q
            } else {
                std::array::from_fn(|i| p[i] + t * (q[i] - p[i]))
            };
            pt[0] = pt[0].clamp(self.x, self.x + self.w);
            pt[1] = pt[1].clamp(self.y, self.y + self.h);
            pt
        };
        Some((at(lo), at(hi)))
    }
    pub fn limit_shift(self, dx: f32, dy: f32) -> (f32, f32) {
        // Allow an oversized legacy object to move back towards the page.
        let axis =
            |p: f32, len: f32, max: f32, d: f32| d.clamp((-p).min(0.), (max - p - len).max(0.));
        (
            axis(self.x, self.w, SHEET.w, dx),
            axis(self.y, self.h, SHEET.h, dy),
        )
    }
    pub fn grow(self, t: f32) -> Self {
        a(self.x - t, self.y - t, self.w + 2. * t, self.h + 2. * t)
    }
    pub fn between(x: f32, y: f32, u: f32, v: f32) -> Self {
        a(x.min(u), y.min(v), (x - u).abs(), (y - v).abs())
    }
    pub fn intersects(self, b: Self) -> bool {
        self.x <= b.x + b.w
            && b.x <= self.x + self.w
            && self.y <= b.y + b.h
            && b.y <= self.y + self.h
    }
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct View {
    pub z: f32,
    pub dx: f32,
    pub dy: f32,
}
impl Default for View {
    fn default() -> Self {
        Self {
            z: 1.,
            dx: 0.,
            dy: 0.,
        }
    }
}
impl View {
    pub fn to(self, x: f32, y: f32) -> (f32, f32) {
        (self.dx + x * self.z, self.dy + y * self.z)
    }
    pub fn from(self, x: f32, y: f32) -> (f32, f32) {
        ((x - self.dx) / self.z, (y - self.dy) / self.z)
    }
    pub fn rect(self, b: Area) -> Area {
        let (x, y) = self.to(b.x, b.y);
        a(x, y, b.w * self.z, b.h * self.z)
    }
    pub fn bound(&mut self) {
        let bound = |pos: f32, len: f32| {
            let spare = len * (1. - self.z);
            if spare >= 0. {
                spare / 2.
            } else {
                pos.clamp(spare, 0.)
            }
        };
        self.dx = bound(self.dx, SHEET.w);
        self.dy = bound(self.dy, SHEET.h);
    }
    pub fn zoom(&mut self, z: f32) {
        let (x, y) = self.from(372., 496.);
        self.z = z.clamp(0.5, 4.);
        self.dx = 372. - x * self.z;
        self.dy = 496. - y * self.z;
    }
}
pub type Pt = [f32; 3];
#[derive(Clone, Serialize, Deserialize, Debug, Default)]
#[serde(default)]
pub struct Item {
    #[serde(skip_serializing_if = "Brush::plain")]
    pub brush: Brush,
    pub kind: String,
    pub rect: Area,
    pub points: Vec<Pt>,
    pub text: String,
    pub size: f32,
    pub gray: u8,
    pub done: bool,
}
impl Item {
    pub fn at(kind: &str, r: Area, t: &str, size: f32) -> Self {
        Self {
            kind: kind.into(),
            rect: r,
            text: t.into(),
            size,
            gray: 22,
            ..Default::default()
        }
    }
    pub fn shift(&mut self, dx: f32, dy: f32) {
        self.rect.x += dx;
        self.rect.y += dy;
        for p in &mut self.points {
            p[0] += dx;
            p[1] += dy
        }
    }
    pub fn add(&mut self, p: Pt) {
        let r = self.rect;
        self.rect = if self.points.is_empty() {
            a(p[0], p[1], 0., 0.)
        } else {
            let x = r.x.min(p[0]);
            let y = r.y.min(p[1]);
            a(x, y, (r.x + r.w).max(p[0]) - x, (r.y + r.h).max(p[1]) - y)
        };
        self.points.push(p)
    }
    pub fn footprint(&self) -> f32 {
        if self.kind == "pen" {
            self.size * self.brush.radius(1.)
        } else {
            self.size.min(24.) * 0.5
        }
    }
    pub fn hit(&self, x: f32, y: f32, r: f32) -> bool {
        let radius = r + self.footprint();
        if !self.rect.grow(radius).has(x, y) {
            return false;
        }
        if self.points.is_empty() {
            return true;
        }
        if self.points.len() == 1 {
            return (self.points[0][0] - x).hypot(self.points[0][1] - y) <= radius;
        }
        self.points.windows(2).any(|s| {
            let (u, v) = (s[0][0], s[0][1]);
            let (dx, dy) = (s[1][0] - u, s[1][1] - v);
            let t = (((x - u) * dx + (y - v) * dy) / (dx * dx + dy * dy).max(0.01)).clamp(0., 1.);
            (u + t * dx - x).hypot(v + t * dy - y) <= radius
        })
    }
}
#[derive(Clone, Serialize, Deserialize, Default)]
pub struct Layer {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hidden: bool,
    pub items: Vec<Item>,
}
impl Layer {
    pub fn label(&self) -> &str {
        if self.name.is_empty() {
            "Original"
        } else {
            &self.name
        }
    }
}
fn zero(n: &usize) -> bool {
    *n == 0
}
#[derive(Clone, Serialize, Deserialize, Default)]
pub struct Page {
    #[serde(default)]
    pub pdf: Option<usize>,
    // Preserve the original items key and wire format for flat notebooks.
    #[serde(flatten)]
    pub base: Layer,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub layers: Vec<Layer>,
    #[serde(default, skip_serializing_if = "zero")]
    pub active: usize,
}
impl Page {
    pub fn layer(&self, i: usize) -> &Layer {
        if i == 0 {
            &self.base
        } else {
            &self.layers[i - 1]
        }
    }
    pub fn layer_mut(&mut self, i: usize) -> &mut Layer {
        if i == 0 {
            &mut self.base
        } else {
            &mut self.layers[i - 1]
        }
    }
    pub fn stack(&self) -> impl Iterator<Item = &Layer> {
        std::iter::once(&self.base).chain(&self.layers)
    }
    pub fn visible(&self) -> impl Iterator<Item = &Item> {
        self.stack().filter(|l| !l.hidden).flat_map(|l| &l.items)
    }
    pub fn paint(&self, g: &mut Board, v: View) {
        for l in self.stack().filter(|l| !l.hidden) {
            g.ink(&l.items, v)
        }
    }
    pub fn upgrade(&mut self) {
        self.layers.push(Layer {
            name: "Ink".into(),
            ..Default::default()
        });
        self.active = 1;
    }
}
#[derive(Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Book {
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub layered: bool,
    pub demo: bool,
    pub id: String,
    pub title: String,
    pub folder: String,
    pub paper: String,
    pub star: bool,
    pub links: Vec<String>,
    pub pages: Vec<Page>,
    pub pos: usize,
    pub pdf: String,
    pub updated: u64,
}
impl Book {
    pub fn new(folder: &str, title: &str) -> Self {
        Self {
            id: unique(),
            title: title.into(),
            folder: folder.into(),
            paper: "dots".into(),
            pages: vec![Page::default()],
            updated: stamp(),
            ..Default::default()
        }
    }
    pub fn save(&self) -> R<()> {
        let _guard = file_lock(".folio-books.lock")?;
        if !root()
            .join("books")
            .join(format!("{}.json", self.id))
            .exists()
            && trash::blocked(&trash::book_key(&self.id))?
        {
            return Err("Notebook moved to Trash on another device".into());
        }
        let path = root().join("books").join(format!("{}.json", self.id));
        // If an edit finished between the background download and the UI
        // reload, retain both editable notebooks before the next save.
        {
            let flag = root().join("pdf-reload").join(&self.id);
            if flag.is_file() && path.exists() {
                let mut incoming = Book::load(&path)?;
                if pdfsync::encode(&incoming)? != pdfsync::encode(self)? {
                    incoming.id = unique();
                    incoming.title = format!("Recovered · {}", incoming.title);
                    put(
                        &root().join("books").join(format!("{}.json", incoming.id)),
                        &serde_json::to_vec(&incoming)?,
                    )?;
                }
                fs::remove_file(flag)?;
            }
        }
        put(&path, &serde_json::to_vec(self)?)
    }
    pub fn page(&self) -> &Page {
        &self.pages[self.pos]
    }
    pub fn page_mut(&mut self) -> &mut Page {
        &mut self.pages[self.pos]
    }
    pub fn writable(&self) -> bool {
        !self.page().layer(self.page().active).hidden
    }
    pub fn items(&self) -> &[Item] {
        &self.page().layer(self.page().active).items
    }
    pub fn items_mut(&mut self) -> &mut Vec<Item> {
        let i = self.page().active;
        &mut self.page_mut().layer_mut(i).items
    }
    // Older versions allowed ink anywhere on the canvas. Offer a reversible
    // fit on the affected page instead of rewriting notebooks on open.
    pub fn overflow(&self) -> Option<Area> {
        if self.is_pdf() {
            return None;
        }
        let bounds = self.items().iter().map(|o| o.rect).reduce(union)?;
        let fits = SHEET.grow(0.001);
        (!fits.has(bounds.x, bounds.y) || !fits.has(bounds.x + bounds.w, bounds.y + bounds.h))
            .then_some(bounds)
    }
    pub fn is_pdf(&self) -> bool {
        self.pages[self.pos].pdf.is_some()
    }
    pub fn load(path: &Path) -> R<Self> {
        let b: Book = serde_json::from_slice(&fs::read(path)?)?;
        if !validid(&b.id)
            || !b.pdf.is_empty() && !dav::safe(&b.pdf)
            || b.pages.is_empty()
            || b.pos >= b.pages.len()
            || (b.layered && !b.pdf.is_empty())
            || b.pages.iter().any(|p| {
                p.active > p.layers.len()
                    || (!b.layered && (!p.layers.is_empty() || p.base.hidden))
                    || p.stack()
                        .any(|l| l.name.chars().count() > 32 || l.name.contains(['\r', '\n']))
            })
        {
            return Err("Invalid notebook".into());
        }
        Ok(b)
    }
}
pub fn validid(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 96
        && id
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-')
}
pub fn unique() -> String {
    static COUNT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(1);
    format!(
        "{:x}-{:x}-{:x}",
        stamp(),
        std::process::id(),
        COUNT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    )
}
pub fn seed() -> R<Vec<Book>> {
    let mut books = vec![];
    let mut home = Book::new("Ideas", "The creative loop");
    home.id = "loop".into();
    home.star = true;
    home.demo = true;
    let art: std::collections::BTreeMap<String, [f32; 4]> =
        serde_json::from_str(include_str!("../assets/art.json"))?;
    for (name, [x, y, w, h]) in art {
        home.items_mut()
            .push(Item::at("art", a(x, y, w, h), &name, 0.))
    }
    for (i, t) in [
        "Write down 5 observations",
        "Connect two unrelated ideas",
        "Sketch a rough prototype",
    ]
    .iter()
    .enumerate()
    {
        let mut o = Item::at("task", a(87., 648. + i as f32 * 58.75, 375., 43.), t, 28.);
        o.done = i == 0;
        home.items_mut().push(o)
    }
    for (i, (folder, title, note)) in [
        (
            "Ideas",
            "Product questions",
            "What would be valuable enough that users would pay?",
        ),
        ("Projects", "Studio redesign", "Make room for ideas."),
        ("Journal", "Field notes", "What caught my attention today?"),
    ]
    .into_iter()
    .enumerate()
    {
        let mut b = Book::new(folder, title);
        b.id = format!("example{i}");
        b.demo = true;
        b.items_mut()
            .push(Item::at("heading", a(62., 125., 600., 55.), title, 44.));
        b.items_mut()
            .push(Item::at("text", a(62., 218., 624., 78.), note, 22.));
        if i == 0 {
            b.items_mut().push(Item::at(
                "task",
                a(62., 318., 537., 47.),
                "Talk to three people this week",
                27.,
            ));
        }
        home.links.push(b.id.clone());
        b.save()?;
        books.push(b);
    }
    home.save()?;
    books.insert(0, home);
    Ok(books)
}
