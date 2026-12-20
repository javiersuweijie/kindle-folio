// A layer owns its vectors. Only the page compositor and exports walk the
// visible stack. Selection, rubber, text editing and undo use the active slice.
use super::*;

#[derive(Default)]
pub struct Rail {
    pub collapsed: bool,
    offset: usize,
    target: Option<usize>,
}
impl Page {
    pub fn insert_layer(&mut self, i: usize, l: Layer) {
        if i == 0 {
            self.layers.insert(0, std::mem::replace(&mut self.base, l))
        } else {
            self.layers.insert(i - 1, l)
        }
    }
    pub fn remove_layer(&mut self, i: usize) -> Layer {
        if i == 0 {
            std::mem::replace(&mut self.base, self.layers.remove(0))
        } else {
            self.layers.remove(i - 1)
        }
    }
}
const ROW: f32 = 136.;
const COUNT: usize = 4;
fn card(g: &mut Board, r: Area) {
    g.round(a(r.x, r.y + 3., r.w, r.h), 16., 158, 0.);
    g.round(r, 16., 255, 0.);
    g.round(r, 16., 40, 1.);
    g.hit(r, "noop");
}
fn choice(g: &mut Board, r: Area, label: &str, id: &str, primary: bool) {
    g.round(r, 10., BLACK, if primary { 0. } else { 1. });
    g.center(
        label,
        r.x + r.w / 2.,
        r.y + r.h / 2. + 6.,
        17.,
        BOLD,
        if primary { 255 } else { BLACK },
    );
    g.hit(r, id)
}
// Thumbnails are intentionally schematic. Never allocate another screen-sized
// canvas or rerasterize pressure-sensitive brushes to paint a 66px thumbnail.
fn thumbnail(g: &mut Board, l: &Layer, x: f32, y: f32) {
    let shade = if l.hidden { 171 } else { 45 };
    let fit = |u: f32, v: f32| {
        (
            x + 13. + u.clamp(0., 744.) * 0.052,
            y + 2. + v.clamp(0., 992.) * 0.052,
        )
    };
    g.round(a(x, y, 66., 56.), 6., 255, 0.);
    g.round(a(x, y, 66., 56.), 6., 166, 0.7);
    let step = l.items.len().div_ceil(550).max(1);
    for item in l.items.iter().step_by(step) {
        if let Some(p) = item.points.first() {
            let (mut u, mut v) = fit(p[0], p[1]);
            if item.points.len() == 1 {
                g.dot(u, v, 0.7, shade)
            }
            let stride = item.points.len().div_ceil(10).max(1);
            for chunk in item.points[1..].chunks(stride) {
                let q = chunk[chunk.len() - 1];
                let (s, t) = fit(q[0], q[1]);
                g.line(u, v, s, t, 0.72, shade);
                (u, v) = (s, t);
            }
        } else {
            let r = item.rect;
            let (u, v) = fit(r.x, r.y);
            let (s, t) = fit(r.x + r.w, r.y + r.h);
            if matches!(item.kind.as_str(), "circle" | "box" | "art") {
                g.round(a(u, v, (s - u).max(1.), (t - v).max(1.)), 1., shade, 0.65);
            } else {
                g.line(u, v, s.min(u + 20.), v, 1., shade)
            }
        }
    }
}
impl Rail {
    pub fn reveal(&mut self, p: &Page) {
        let row = p.layers.len() - p.active;
        self.offset = self
            .offset
            .min(row)
            .max((row + 1).saturating_sub(COUNT))
            .min((p.layers.len() + 1).saturating_sub(COUNT));
    }
    pub fn area(&self, b: &Book) -> Option<Area> {
        if !b.layered {
            return None;
        }
        if self.collapsed {
            return Some(a(514., 791., 174., 54.));
        }
        let n = b.page().layers.len() + 1;
        let h = 100. + ROW * n.min(COUNT) as f32 + if n > COUNT { 84. } else { 0. };
        Some(a(636., 470. - h * 0.5, 92., h))
    }
    pub fn update_thumb(&self, g: &mut Board, b: &Book) {
        let Some(area) = self.area(b).filter(|_| !self.collapsed) else {
            return;
        };
        let page = b.page();
        let row = page.layers.len() - page.active;
        if !(self.offset..self.offset + COUNT).contains(&row) {
            return;
        }
        let y = area.y
            + 61.
            + (row - self.offset) as f32 * ROW
            + if page.layers.len() >= COUNT { 42. } else { 0. };
        thumbnail(g, page.layer(page.active), area.x + 13., y);
        g.publish_region(a(area.x + 12., y - 1., 68., 58.), 3);
    }
    pub fn draw(&self, g: &mut Board, b: &Book) {
        let Some(r) = self.area(b) else { return };
        let p = b.page();
        card(g, r);
        if self.collapsed {
            let l = p.layer(p.active);
            let x = r.x + 26.;
            let y = r.y + 26.;
            for dy in [-5., 0., 5.] {
                g.line(x - 10., y + dy, x, y + 5. + dy, 1.8, BLACK);
                g.line(x, y + 5. + dy, x + 10., y + dy, 1.8, BLACK);
            }
            g.line(x - 10., y - 5., x, y - 10., 1.8, BLACK);
            g.line(x, y - 10., x + 10., y - 5., 1.8, BLACK);
            let label = g.fit(l.label(), 95., 16., BOLD);
            g.text(&label, x + 21., y + 6., 16., BOLD, BLACK);
            if l.hidden {
                g.icon("eye-off", r.x + 155., y, 19., BLACK)
            }
            g.hit(r, "showLayers");
            return;
        }
        let x = r.x + 46.;
        let mut y = r.y + 25.;
        g.line(x, y - 8., x, y + 8., 2., BLACK);
        for d in [-8., 8.] {
            g.line(x + d, y, x, y + 8., 2., BLACK)
        }
        g.hit(a(r.x, r.y, r.w, 50.), "hideLayers");
        y += 25.;
        let n = p.layers.len() + 1;
        let skip = self.offset.min(n.saturating_sub(COUNT));
        if n > COUNT {
            for d in [-6., 6.] {
                g.line(
                    x + d,
                    y + 24.,
                    x,
                    y + 18.,
                    2.,
                    if skip == 0 { 175 } else { BLACK },
                )
            }
            g.hit(a(r.x, y, r.w, 42.), "layersUp");
            y += 42.;
        }
        for i in (0..n).rev().skip(skip).take(COUNT) {
            let l = p.layer(i);
            g.fill(a(x - 39., y, 78., 0.75), 170);
            let active = i == p.active;
            if active {
                g.round(a(x - 39., y + 6., 78., 89.), 10., BLACK, 0.)
            }
            thumbnail(g, l, x - 33., y + 11.);
            let font = if active { BOLD } else { FONT };
            let label = g.fit(l.label(), 70., 15., font);
            g.center(
                &label,
                x,
                y + 85.,
                15.,
                font,
                if active { 255 } else { BLACK },
            );
            g.hit(a(r.x, y, r.w, 95.), format!("layer:{i}"));
            g.icon(
                if l.hidden { "eye-off" } else { "eye" },
                x,
                y + 115.,
                22.,
                BLACK,
            );
            g.hit(a(r.x, y + 95., r.w, 41.), format!("eye:{i}"));
            y += ROW;
        }
        g.fill(a(x - 39., y, 78., 0.75), 170);
        if n > COUNT {
            g.icon(
                "chevron-down",
                x,
                y + 21.,
                20.,
                if skip + COUNT == n { 175 } else { BLACK },
            );
            g.hit(a(r.x, y, r.w, 42.), "layersDown");
            y += 42.;
        }
        g.icon("plus", x, y + 24., 25., BLACK);
        g.hit(a(r.x, y, r.w, 50.), "addLayer");
    }
}
impl App {
    pub(crate) fn clear_picks(&mut self) {
        self.lasso.clear();
        self.paste_target = None;
        self.sel = None
    }
    pub(crate) fn discard_layer_dialog(&mut self) {
        if self.rail.target.take().is_some() || self.menu == "layerUpgrade" {
            self.show("");
            self.entry = Entry::default();
        }
        self.rail.offset = 0;
    }
    pub(crate) fn edit_layer(&mut self, i: usize) {
        if !self.b().layered || i > self.b().page().layers.len() {
            return;
        }
        self.clear_picks();
        self.rail.target = Some(i);
        let name = self.b().page().layer(i).label().to_owned();
        self.edit("layerName", "Edit layer", &name);
        self.entry.mark = Some(0);
    }
    pub(crate) fn rename_layer(&mut self, name: &str) -> R<()> {
        if name.chars().count() > 32 || name.contains(['\n', '\r']) {
            return Err("Use a single line of up to 32 characters".into());
        }
        let i = self.rail.target.take().ok_or("Select the layer again")?;
        let old = std::mem::replace(&mut self.bm().page_mut().layer_mut(i).name, name.to_owned());
        self.bm().page_mut().active = i;
        self.remember(History::Rename(old));
        self.show("");
        self.save()
    }
    pub(crate) fn layer_action(&mut self, cmd: &str) -> R<bool> {
        if cmd == "close" {
            self.rail.target = None;
            return Ok(false);
        }
        if cmd == "upgradeLayers" && !self.b().layered && self.b().pdf.is_empty() {
            self.show("layerUpgrade");
            return Ok(true);
        }
        if cmd == "confirmUpgrade"
            && self.menu == "layerUpgrade"
            && !self.b().layered
            && self.b().pdf.is_empty()
        {
            self.clear_picks();
            self.undo.clear();
            self.redo.clear();
            self.bm().layered = true;
            for p in &mut self.bm().pages {
                p.upgrade()
            }
            self.rail = Rail::default();
            self.show("");
            self.save()?;
            return Ok(true);
        }
        if !self.b().layered {
            return Ok(false);
        }
        let (key, idx) = cmd.split_once(':').unwrap_or((cmd, ""));
        let n = self.b().page().layers.len() + 1;
        match key {
            "hideLayers" | "showLayers" => {
                self.rail.collapsed = key == "hideLayers";
                self.rail.reveal(self.books[self.idx].page());
                self.show("");
            }
            "layersUp" => self.rail.offset = self.rail.offset.saturating_sub(1),
            "layersDown" => self.rail.offset = (self.rail.offset + 1).min(n.saturating_sub(COUNT)),
            "layer" | "eye" => {
                let i = idx.parse::<usize>()?;
                if i >= n {
                    return Ok(true);
                }
                self.clear_picks();
                self.msg.clear();
                let p = self.bm().page_mut();
                if key == "layer" {
                    p.active = i
                } else {
                    let l = p.layer_mut(i);
                    l.hidden = !l.hidden;
                    self.save()?;
                }
                if !self.b().writable() {
                    self.say("Layer hidden · Tap the eye to show it")
                }
            }
            "addLayer" => {
                self.clear_picks();
                self.remember(History::Layer(n, None));
                let p = self.bm().page_mut();
                let mut num = n + 1;
                while p.stack().any(|l| l.label() == format!("Layer {num}")) {
                    num += 1
                }
                p.layers.push(Layer {
                    name: format!("Layer {num}"),
                    ..Default::default()
                });
                p.active = n;
                self.rail.offset = 0;
                self.msg.clear();
                self.save()?;
            }
            "deleteLayer" if self.rail.target.is_some() && n > 1 => self.show("layerDelete"),
            "cancelLayerDelete" if self.menu == "layerDelete" => self.show("edit"),
            "confirmLayerDelete" if self.menu == "layerDelete" && n > 1 => {
                let i = self.rail.target.take().ok_or("Select the layer again")?;
                self.clear_picks();
                let removed = self.bm().page_mut().remove_layer(i);
                self.remember(History::Layer(i, Some(removed)));
                let p = self.bm().page_mut();
                if p.active > i || p.active == n - 1 {
                    p.active -= 1
                }
                self.rail.reveal(self.books[self.idx].page());
                self.show("");
                self.save()?;
                self.say("Layer deleted · Undo to restore")
            }
            _ => return Ok(false),
        }
        Ok(true)
    }
    pub(crate) fn layer_confirmation(&mut self) {
        let upgrade = self.menu == "layerUpgrade";
        let (title, description, button, cmd, cancel) = if upgrade {
            ("Upgrade to layers?", "Keep each page on Original and add an empty Ink layer. Update Folio on all devices before syncing this notebook.".to_owned(),"Upgrade","confirmUpgrade","close")
        } else {
            let Some(i) = self.rail.target else { return };
            (
                "Delete layer?",
                format!(
                    "Remove “{}” and its contents from this page? You can undo this.",
                    self.b().page().layer(i).label()
                ),
                "Delete layer",
                "confirmLayerDelete",
                "cancelLayerDelete",
            )
        };
        let g = &mut self.board;
        card(g, a(116., 316., 512., 290.));
        g.text(title, 144., 369., 25., BOLD, BLACK);
        for (i, s) in g.wrap(&description, 450., 18., FONT).iter().enumerate() {
            g.text(s, 144., 409. + 28. * i as f32, 18., FONT, 45);
        }
        choice(g, a(144., 521., 205., 56.), "Cancel", cancel, false);
        choice(g, a(393., 521., 205., 56.), button, cmd, true)
    }
    pub(crate) fn layer_keyboard(&mut self) {
        self.board
            .page(&self.books[self.idx], self.pdf.as_ref(), self.view);
        self.chrome();
        let book = &self.books[self.idx];
        let g = &mut self.board;
        g.hit(SHEET, "close");
        g.fill(a(0., 583., 744., 409.), BG);
        g.fill(a(0., 583., 744., 1.), 140);
        card(g, a(110., 189., 524., 310.));
        g.text("Edit layer", 136., 240., 25., BOLD, BLACK);
        g.button("x", 596., 233., 21., BLACK, "close");
        g.text("Layer name", 136., 280., 17., FONT, 48);
        g.round(a(136., 295., 472., 82.), 10., BLACK, 1.);
        if !book.page().layers.is_empty() {
            choice(
                g,
                a(136., 410., 171., 56.),
                "Delete layer",
                "deleteLayer",
                false,
            )
        }
        choice(g, a(474., 410., 134., 56.), "Save", "done", true);
        self.draw_input()
    }
}
