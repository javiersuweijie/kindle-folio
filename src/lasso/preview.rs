//! A grayscale layer for moving selected ink over a stationary page.
use super::{ui::outline, *};

// One selection owns the cache. The first repaint after lift or cancellation
// discards it. The notebook itself stays untouched throughout the drag.
pub(crate) struct Preview {
    previous: Option<(i32, i32)>,
    stamp: Option<Stamp>,
}
const PAD: f32 = 16.;
struct Stamp {
    rect: Rect,
    pixels: Vec<u8>,
    under: Vec<u8>,
}
impl Stamp {
    fn region(area: Area) -> Option<Rect> {
        let x = (area.x * K).floor();
        let y = (area.y * K).floor();
        let w = ((area.x + area.w) * K).ceil() - x;
        let h = ((area.y + area.h) * K).ceil() - y;
        if !(1.0..=W as f32).contains(&w) || !(1.0..=H as f32).contains(&h) {
            return None;
        }
        Some(Rect {
            x: x as i32,
            y: y as i32,
            w: w as i32,
            h: h as i32,
        })
    }
    fn render(group: &Group, g: &mut Board, v: View, area: Area) -> Option<Self> {
        let rect = Self::region(area)?;
        let mut pixels = Vec::new();
        // Two bytes per pixel of the clipped selection at most. Reserve
        // before editing scratch pixels so allocation failure is harmless.
        let size = (rect.w * rect.h) as usize;
        let mut under = Vec::new();
        pixels.try_reserve_exact(size).ok()?;
        under.try_reserve_exact(size).ok()?;
        under.resize(size, 0);
        // Reuse the canvas as scratch before painting the stationary scene.
        // No PDF pixels, grid, or unselected pieces enter the moving layer.
        let stride = W as usize * 4;
        let bytes = rect.w as usize * 4;
        for row in g
            .pix
            .data_mut()
            .chunks_exact_mut(stride)
            .take(rect.h as usize)
        {
            row[..bytes].fill(255);
        }
        let local = View {
            dx: v.dx - rect.x as f32 / K,
            dy: v.dy - rect.y as f32 / K,
            ..v
        };
        group.foreground(g, local);
        outline(g, local.rect(group.bounds));
        for row in g.pix.data().chunks_exact(stride).take(rect.h as usize) {
            pixels.extend(row[..bytes].chunks_exact(4).map(|c| c[0]));
        }
        Some(Self {
            rect,
            pixels,
            under,
        })
    }
    // Restore the previous footprint before saving the next one, even
    // when they overlap. No full-page conversion or allocation per frame.
    fn transfer(
        &mut self,
        gray: &mut [u8],
        (dx, dy): (i32, i32),
        focus: bool,
        rail: Option<Area>,
        restore: bool,
    ) {
        let x = self.rect.x + dx;
        let y = self.rect.y + dy;
        let l = x.max(0);
        let r = (x + self.rect.w).min(W);
        if r <= l {
            return;
        }
        let (top, bottom, bar) = if focus {
            (0, H, a(680., 928., 50., 50.))
        } else {
            ((74. * K) as i32, (941. * K) as i32, crate::ui::BAR.grow(3.))
        };
        // A darken preview keeps paper and PDF text visible through the
        // layer. On lift, the normal vector renderer restores exact stacking.
        for j in y.max(top)..(y + self.rect.h).min(bottom) {
            let mut blend = |left: i32, right: i32| {
                if left >= right {
                    return;
                }
                let src = ((j - y) * self.rect.w + left - x) as usize;
                let dst = (j * W + left) as usize;
                let n = (right - left) as usize;
                let paper = &mut self.under[src..src + n];
                let out = &mut gray[dst..dst + n];
                if restore {
                    out.copy_from_slice(paper);
                    return;
                }
                paper.copy_from_slice(out);
                for (p, &ink) in out.iter_mut().zip(&self.pixels[src..src + n]) {
                    *p = (*p).min(ink);
                }
            };
            let on_row = |b: Area| j >= (b.y * K) as i32 && j < ((b.y + b.h) * K).ceil() as i32;
            if let Some(obstacle) = rail
                .filter(|r| on_row(*r))
                .or_else(|| on_row(bar).then_some(bar))
            {
                blend(l, r.min((obstacle.x * K) as i32));
                blend(l.max(((obstacle.x + obstacle.w) * K).ceil() as i32), r);
            } else {
                blend(l, r);
            }
        }
    }
}
impl App {
    // Prepare after the selection is visible and before the next contact.
    // The gray display and popup hit targets stay live while pix is reused.
    pub(crate) fn warm_lasso(&mut self) {
        if self.lasso.preview.is_some() || !self.menu.is_empty() || !self.msg.is_empty() {
            return;
        }
        let Some(bounds) = self.lasso.bounds() else {
            return;
        };
        let at = self.view.rect(bounds).grow(PAD);
        if Stamp::region(at).is_some() {
            let hits = std::mem::take(&mut self.board.hits);
            self.prepare_group(at, 0., 0.);
            self.board.hits = hits;
        }
    }
    fn prepare_group(&mut self, origin: Area, dx: f32, dy: f32) {
        let Some(group) = self.lasso.pick.as_ref() else {
            return;
        };
        let v = self.view;
        let stamp = Stamp::render(group, &mut self.board, v, origin);
        let book = &self.books[self.idx];
        self.board.paper(book, self.pdf.as_ref(), v);
        for (i, l) in book.page().stack().enumerate() {
            if i == book.page().active {
                group.background(&mut self.board, &l.items, v)
            } else if !l.hidden {
                self.board.ink(&l.items, v)
            }
        }
        if stamp.is_none() {
            let shifted = View {
                dx: v.dx + dx,
                dy: v.dy + dy,
                ..v
            };
            group.foreground(&mut self.board, shifted);
            outline(&mut self.board, shifted.rect(group.bounds));
        }
        if !book.is_pdf() {
            self.board.mat(v, SHEET);
        }
        self.chrome();
        self.lasso.preview = Some(Preview {
            previous: None,
            stamp,
        });
    }
    pub(crate) fn preview_group(&mut self, dx: f32, dy: f32) {
        let Some(group) = self.lasso.pick.as_ref() else {
            return;
        };
        let v = self.view;
        let origin = v.rect(group.bounds).grow(PAD);
        let pos = ((dx * K).round() as i32, (dy * K).round() as i32);
        let old = self.lasso.preview.as_ref().and_then(|p| p.previous);
        if old == Some(pos) {
            return;
        }
        // Only the first frame has a popup to erase. Including it after
        // that makes the refresh region grow as we move away from it.
        let first = old.is_none();
        let old = old.unwrap_or_default();
        let shift = |(x, y): (i32, i32)| {
            a(
                origin.x + x as f32 / K,
                origin.y + y as f32 / K,
                origin.w,
                origin.h,
            )
        };
        let mut dirty = union(shift(old), shift(pos)).grow(1.);
        if first {
            if let Some(panel) = self.lasso_panel() {
                dirty = union(dirty, panel.grow(5.));
            }
        }
        // Fall back to vector frames if a zoomed selection exceeds the
        // display or its small grayscale allocation could not be made.
        if self
            .lasso
            .preview
            .as_ref()
            .is_none_or(|p| p.stamp.is_none())
        {
            self.prepare_group(origin, dx, dy);
        }
        let rail = self
            .rail
            .area(self.b())
            .filter(|_| !self.focus)
            .map(|r| r.grow(4.));
        let Some(preview) = self.lasso.preview.as_mut() else {
            return;
        };
        preview.previous = Some(pos);
        self.board
            .composite(dirty, 4, first || preview.stamp.is_none(), |gray| {
                if let Some(stamp) = &mut preview.stamp {
                    if !first {
                        stamp.transfer(gray, old, self.focus, rail, true);
                    }
                    stamp.transfer(gray, pos, self.focus, rail, false);
                }
            });
    }
}
