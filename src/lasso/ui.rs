use super::*;
use std::f32::consts::TAU;

const LINES: usize = 9;
const SPIN: Area = Area {
    x: 338.,
    y: 383.,
    w: 68.,
    h: 68.,
};
const POP_W: f32 = 502.;
impl Lasso {
    pub fn panel(&self, v: View, right: f32) -> Option<Area> {
        let r = v.rect(self.bounds()?).grow(10.);
        let x = (r.x + r.w / 2. - POP_W / 2.).clamp(14., right - POP_W);
        let y = if r.y >= 151. {
            r.y - 68.
        } else {
            (r.y + r.h + 14.).min(798.)
        };
        Some(a(x, y.clamp(84., 798.), POP_W, 54.))
    }
}
fn card(g: &mut Board, r: Area, radius: f32) {
    g.round(a(r.x, r.y + 3., r.w, r.h), radius, 173, 0.);
    g.round(r, radius, BG, 0.);
    g.round(r, radius, 69, 1.)
}
pub(super) fn outline(g: &mut Board, r: Area) {
    let r = r.grow(9.);
    for sign in [0., 1.] {
        let x = r.x + sign * r.w;
        let y = r.y + sign * r.h;
        let mut t = 0.;
        while t < r.w {
            g.line(r.x + t, y, r.x + (t + 6.).min(r.w), y, 1.45, 43);
            t += 10.;
        }
        t = 0.;
        while t < r.h {
            g.line(x, r.y + t, x, r.y + (t + 6.).min(r.h), 1.45, 43);
            t += 10.;
        }
        for corner in [r.x, r.x + r.w] {
            g.dot(corner, y, 3.2, BLACK)
        }
    }
}
impl Board {
    pub fn lasso_icon(&mut self, x: f32, y: f32, c: u8) {
        let mut path = tiny_skia::PathBuilder::new();
        path.move_to(-6., 6.);
        path.cubic_to(-15., 3., -14., -10., 0., -10.);
        path.cubic_to(17., -10., 16., 7., 0., 7.);
        path.line_to(-2., 7.);
        path.move_to(-4., 9.);
        path.cubic_to(-4., 14., 6., 15., 9., 10.);
        if let Some(p) = path.finish() {
            let mut paint = tiny_skia::Paint::default();
            paint.set_color_rgba8(c, c, c, 255);
            let stroke = tiny_skia::Stroke {
                width: 2.,
                line_cap: tiny_skia::LineCap::Round,
                ..Default::default()
            };
            self.pix.stroke_path(
                &p,
                &paint,
                &stroke,
                tiny_skia::Transform::from_row(K, 0., 0., K, x * K, y * K),
                None,
            );
        }
        self.dot(x - 4., y + 6., 3.6, c);
        self.dot(x - 4., y + 6., 1.6, if c == 255 { 20 } else { BG });
    }
    pub fn lasso_segment(&mut self, v: View, p: Pt, q: Pt, live: bool) {
        let (x, y) = v.to(p[0], p[1]);
        let (u, w) = v.to(q[0], q[1]);
        self.line(x, y, u, w, 1.45, 54);
        if live {
            self.publish(Area::between(x, y, u, w).grow(2.), true)
        }
    }
}
impl App {
    pub fn lasso_panel(&self) -> Option<Area> {
        let right = if self.b().layered && !self.focus && !self.rail.collapsed {
            624.
        } else {
            730.
        };
        self.lasso.panel(self.view, right)
    }
    pub fn draw_group(&mut self) {
        if let Some((x, y)) = self.paste_target {
            let right = if self.b().layered && !self.focus && !self.rail.collapsed {
                624.
            } else {
                730.
            };
            let u = (x - 83.).clamp(14., right - 166.);
            let v = if y < 160. {
                y + 22.
            } else {
                (y - 80.).min(792.)
            };
            let g = &mut self.board;
            g.hit(SHEET, "deselect");
            g.dot(x, y, 8., BLACK);
            g.dot(x, y, 6., 255);
            g.dot(x, y, 3., BLACK);
            card(g, a(u, v, 166., 58.), 14.);
            g.round(a(u + 5., v + 5., 108., 48.), 10., BLACK, 0.);
            g.icon("copy", u + 26., v + 29., 19., 255);
            g.text("Paste", u + 46., v + 35., 17., BOLD, 255);
            g.hit(a(u, v, 114., 58.), "inkPaste");
            g.button("x", u + 139., v + 29., 20., BLACK, "deselect");
            return;
        }
        let Some(r) = self.lasso.bounds() else {
            return;
        };
        let panel = self.lasso_panel();
        let g = &mut self.board;
        outline(g, self.view.rect(r));
        if !self.menu.is_empty() {
            return;
        }
        let Some(panel) = panel else {
            return;
        };
        let (x, y) = (panel.x, panel.y);
        card(g, panel, 14.);
        g.hit(panel, "noop");
        for dx in [187., 451.] {
            g.fill(a(x + dx, y + 13., 0.8, 28.), 159)
        }
        for (at, width, icon, label, cmd) in [
            (0., 98., "copy", "Copy", "inkCopy"),
            (98., 89., "", "Cut", "inkCut"),
            (187., 151., "sparkles", "Transcribe", "inkTranscribe"),
            (338., 113., "trash-2", "Delete", "inkDelete"),
        ] {
            let cx = x + at + 24.;
            let cy = y + 27.;
            if icon.is_empty() {
                for sign in [-1., 1.] {
                    g.dot(cx - 5., cy + sign * 5., 3.6, BLACK);
                    g.dot(cx - 5., cy + sign * 5., 1.9, BG);
                    g.line(cx - 2., cy + sign * 3., cx + 8., cy - sign * 7., 1.8, BLACK);
                }
            } else {
                g.icon(icon, cx, cy, 20., BLACK)
            }
            g.text(label, cx + 17., cy + 6., 17., BOLD, BLACK);
            g.hit(a(x + at, y, width, 54.), cmd)
        }
        g.button("x", x + 477., y + 27., 21., BLACK, "deselect");
    }
    pub fn draw_spinner(&mut self, partial: bool) {
        let g = &mut self.board;
        g.fill(SPIN, BG);
        for i in 0..8 {
            let t = (i + self.lasso.spin) as f32 * TAU / 8.;
            let (s, c) = t.sin_cos();
            g.line(
                372. + c * 14.,
                417. + s * 14.,
                372. + c * 24.,
                417. + s * 24.,
                4.5,
                203 - i as u8 * 26,
            );
        }
        if partial {
            g.publish_region(SPIN, 2);
        }
    }
    pub fn transcript_modal(&mut self) {
        let g = &mut self.board;
        // Keep the page visible beneath the sheet, with no active controls.
        let mut veil = tiny_skia::Paint::default();
        veil.set_color_rgba8(255, 255, 255, 171);
        if let Some(rect) = tiny_skia::Rect::from_xywh(0., 0., W as f32, H as f32) {
            g.pix
                .fill_rect(rect, &veil, tiny_skia::Transform::identity(), None);
        }
        g.hit(a(0., 0., 744., 992.), "noop");
        if self.menu == WAIT {
            card(g, a(149., 351., 446., 284.), 22.);
            g.center("Transcribing…", 372., 488., 25., BOLD, BLACK);
            g.center(
                "Only the selected content is sent.",
                372.,
                523.,
                17.,
                FONT,
                70,
            );
            let stop = a(275., 554., 194., 52.);
            g.round(stop, 12., 73, 1.);
            g.center("Cancel", 372., 586., 18., BOLD, BLACK);
            g.hit(stop, "close");
            self.draw_spinner(false);
            return;
        }
        card(g, a(53., 136., 638., 720.), 22.);
        g.icon("sparkles", 97., 183., 26., BLACK);
        g.text("Transcription", 123., 191., 25., BOLD, BLACK);
        g.round(a(298., 165., 65., 31.), 9., 230, 0.);
        g.center("Draft", 330., 186., 15., BOLD, 48);
        g.button("x", 647., 182., 25., BLACK, "close");
        // Keep the source visible for comparison, including while paging a
        // longer transcript. Render from the same vectors sent to vision.
        g.round(a(83., 222., 578., 180.), 12., 255, 0.);
        if let Some(group) = self.lasso.pick.as_ref() {
            let b = group.bounds;
            let z = (544. / b.w.max(1.)).min(150. / b.h.max(1.)).min(1.6);
            let view = View {
                dx: 372. - (b.x + b.w / 2.) * z,
                dy: 312. - (b.y + b.h / 2.) * z,
                z,
            };
            for item in group.selected() {
                g.ink(std::slice::from_ref(item), view);
            }
        }
        g.round(a(83., 222., 578., 180.), 12., 157, 1.);
        let lines = g.wrap(&self.lasso.draft, 564., 21., FONT);
        let pages = lines.len().div_ceil(LINES).max(1);
        self.lasso.page = self.lasso.page.min(pages - 1);
        let page = self.lasso.page;
        for (i, line) in lines.iter().skip(page * LINES).take(LINES).enumerate() {
            g.text(line, 90., 449. + i as f32 * 29., 21., FONT, BLACK);
        }
        if pages > 1 {
            g.center(
                &format!("{} / {pages}", page + 1),
                372.,
                719.,
                16.,
                BOLD,
                58,
            );
            if page > 0 {
                g.button("chevron-left", 277., 713., 21., BLACK, "lessRows")
            }
            if page + 1 < pages {
                g.button("chevron-right", 467., 713., 21., BLACK, "moreRows")
            }
        } else {
            g.text(
                "Check the text before replacing your selection.",
                90.,
                720.,
                16.,
                FONT,
                76,
            );
        }
        g.fill(a(82., 744., 580., 1.), 162);
        for (x, w, label, action) in [
            (82., 132., "Cancel", "close"),
            (326., 116., "Edit", "inkEdit"),
            (456., 204., "Replace ink", "inkReplace"),
        ] {
            let r = a(x, 773., w, 54.);
            if action != "close" {
                g.round(r, 12., BLACK, if action == "inkReplace" { 0. } else { 1. });
            }
            g.center(
                label,
                x + w / 2.,
                806.,
                18.,
                BOLD,
                if action == "inkReplace" { 255 } else { BLACK },
            );
            g.hit(r.grow(3.), action);
        }
    }
}
