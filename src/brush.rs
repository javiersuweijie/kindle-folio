// The third stroke coordinate is nib pressure. Fountain ink records its
// effective pressure at input time, so playback never depends on render speed.
use super::*;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Brush {
    #[default]
    Pen,
    Pencil,
    Fountain,
    Felt,
}
pub const BRUSHES: [Brush; 4] = [Brush::Pen, Brush::Pencil, Brush::Fountain, Brush::Felt];
pub const WEIGHTS: [f32; 4] = [1.2, 2.4, 4., 7.];

impl Brush {
    pub fn plain(&self) -> bool {
        *self == Self::Pen
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::Pen => "Pen",
            Self::Pencil => "Graphite pencil",
            Self::Fountain => "Fountain pen",
            Self::Felt => "Felt marker",
        }
    }
    pub fn radius(self, pressure: f32) -> f32 {
        match self {
            Self::Pen => 0.29 + 0.42 * pressure,
            Self::Pencil => 0.34 + 0.65 * pressure,
            Self::Fountain => 0.14 + 1.18 * pressure,
            Self::Felt => 2.,
        }
    }
}

// Millisecond event times come from evdev or AppKit. Older desktop hosts
// provide no event time, so use monotonic elapsed time for those packets.
pub struct Dynamics {
    last: Option<u32>,
    arrival: Instant,
    speed: Option<f32>,
}
impl Dynamics {
    pub fn new(time: Option<u32>) -> Self {
        Self {
            last: time,
            arrival: Instant::now(),
            speed: None,
        }
    }
    pub fn fountain(&mut self, time: Option<u32>, dx: f32, dy: f32, pressure: f32) -> f32 {
        let elapsed = time
            .zip(self.last)
            .map(|(t, old)| t.wrapping_sub(old) as f32)
            .unwrap_or_else(|| self.arrival.elapsed().as_secs_f32() * 1000.);
        self.last = time;
        self.arrival = Instant::now();
        let distance = dx.hypot(dy).max(0.001);
        let ms = elapsed.clamp(1., 100.);
        let speed = (distance / ms).min(3.);
        let speed = self
            .speed
            .map_or(speed, |v| v + (speed - v) * ms / (ms + 14.));
        self.speed = Some(speed);
        // Broad downstrokes and fine diagonal upstrokes with a slanted nib.
        let nib = 0.48 + 0.52 * ((0.5 * dx + 0.866 * dy) / distance).abs();
        let flow = 0.18 + 0.82 / (1. + speed * 2.3);
        ((0.56 + 0.7 * pressure) * nib * flow).clamp(0., 1.)
    }
}

fn grain(x: i32, y: i32) -> f32 {
    let mut h = (x as u32).wrapping_mul(0x85eb_ca6b) ^ (y as u32).wrapping_mul(0x9e37_79b9);
    h ^= h >> 16;
    h = h.wrapping_mul(0x7feb_352d);
    (h >> 24) as f32 / 255.
}

impl Board {
    // Walk a narrow strip even when a long diagonal spans the whole display.
    pub fn styled_segment(&mut self, v: View, p: Pt, q: Pt, o: &Item, first: bool) -> Area {
        let (x, y) = v.to(p[0], p[1]);
        let (u, w) = v.to(q[0], q[1]);
        let scale = K * v.z;
        let radius =
            |pressure: f32| (o.brush.radius(pressure.clamp(0., 1.)) * o.size * scale).max(0.65);
        let (r0, r1) = (radius(p[2]), radius(q[2]));
        let r = r0.max(r1) + 0.5;
        let (dx, dy) = ((u - x) * K, (w - y) * K);
        let len2 = dx * dx + dy * dy;
        let inv = 1. / len2.max(0.0001);
        let (px, py) = (x * K, y * K);
        let top = ((py.min(w * K) - r).floor() as i32).max(0);
        let bottom = ((py.max(w * K) + r).ceil() as i32).min(H);
        let data = self.pix.data_mut();
        for row in top..bottom {
            let b = row as f32 + 0.5 - py;
            let (l, h) = if dy.abs() < 0.001 {
                (px, u * K)
            } else {
                (
                    px + dx * ((b - r) / dy).clamp(0., 1.),
                    px + dx * ((b + r) / dy).clamp(0., 1.),
                )
            };
            let left = ((l.min(h) - r).floor() as i32).max(0);
            let right = ((l.max(h) + r).ceil() as i32).min(W);
            for col in left..right {
                let a = col as f32 + 0.5 - px;
                let t = ((a * dx + b * dy) * inv).clamp(0., 1.);
                let d2 = (a - t * dx).powi(2) + (b - t * dy).powi(2);
                if d2 >= r * r {
                    continue;
                }
                let coverage = (r0 + (r1 - r0) * t + 0.5 - d2.sqrt()).clamp(0., 1.);
                if coverage <= 0. {
                    continue;
                }
                let pressure = p[2] + t * (q[2] - p[2]);
                let mut alpha = coverage;
                let mut shade = o.gray;
                match o.brush {
                    Brush::Felt => {
                        // The previous segment already laid ink under its end
                        // cap. Deposit only the missing coverage. A later pass
                        // through that pixel, even on this same stroke, builds up.
                        const DENSITY: f32 = 0.42;
                        let cap = if first {
                            0.
                        } else {
                            (r0 + 0.5 - (a * a + b * b).sqrt()).clamp(0., 1.)
                        };
                        alpha = DENSITY * (coverage - cap).max(0.) / (1. - DENSITY * cap);
                    }
                    Brush::Pencil => {
                        // Paper grain is stationary in page space, not randomized
                        // each time the selection or display is redrawn.
                        let gx = ((col as f32 + 0.5 - v.dx * K) / v.z).floor() as i32;
                        let gy = ((row as f32 + 0.5 - v.dy * K) / v.z).floor() as i32;
                        let tooth = grain(gx, gy) * 0.76 + grain(gx >> 1, gy >> 1) * 0.24;
                        let tone = (0.16 + pressure * 0.83 + (tooth - 0.5) * 0.99
                            - (1. - coverage) * 0.24)
                            .clamp(0., 1.);
                        shade = (255. - (255. - shade as f32) * tone).round() as u8;
                    }
                    _ => {}
                }
                if alpha <= 0. {
                    continue;
                }
                let j = ((row * W + col) * 4) as usize;
                let pixel = &mut data[j..j + 4];
                let opacity = (alpha * 255.).round() as u32;
                for c in &mut pixel[..3] {
                    let ink = if o.brush == Brush::Fountain {
                        shade
                    } else {
                        shade.min(*c)
                    };
                    *c = ((*c as u32 * (255 - opacity) + ink as u32 * opacity + 127) / 255) as u8;
                }
                pixel[3] = 255;
            }
        }
        Area::between(x, y, u, w).grow(r / K + 1.)
    }
}
