// The same UTF-8 byte ranges drive drawing, pen hit testing and editing.
// Line breaks introduced by wrapping never become part of the saved text.
use super::*;
use std::ops::Range;

const LEFT: f32 = 35.;
const HEIGHT: f32 = 30.;
const SIZE: f32 = 19.;
const WIDTH: f32 = 673.;

#[derive(PartialEq)]
pub struct Line {
    source: Range<usize>,
    label: String,
    caret: Option<usize>,
    selected: Range<usize>,
    newline: bool,
}

// Use the font's actual advances on both the canvas and the keyboard.
pub fn nearest(g: &Board, text: &str, x: f32, size: f32, masked: bool) -> usize {
    let mut pos = 0.;
    for (i, c) in text.char_indices() {
        let ch = if masked { '•' } else { c };
        let w = g.width(ch.encode_utf8(&mut [0; 4]), size, FONT);
        if pos + w / 2. > x {
            return i;
        }
        pos += w;
    }
    text.len()
}

impl Entry {
    pub fn selection(&self) -> Range<usize> {
        let at = self.mark.unwrap_or(self.cursor);
        at.min(self.cursor)..at.max(self.cursor)
    }

    pub fn deletion(&self, forward: bool) -> Range<usize> {
        let r = self.selection();
        if !r.is_empty() {
            r
        } else if forward {
            self.cursor..self.right()
        } else {
            self.left()..self.cursor
        }
    }

    pub fn navigate(&mut self, key: &str, extend: bool) {
        let r = self.selection();
        if extend {
            self.mark.get_or_insert(self.cursor);
        } else {
            self.mark = None;
        }
        self.cursor = match key {
            "home" => 0,
            "end" => self.text.len(),
            "left" if !extend && !r.is_empty() => r.start,
            "right" if !extend && !r.is_empty() => r.end,
            "left" => self.left(),
            _ => self.right(),
        };
    }

    fn inset(&self) -> f32 {
        if self.mode == "layerName" {
            149.
        } else {
            LEFT
        }
    }
    fn width(&self) -> f32 {
        if self.mode == "layerName" {
            445.
        } else {
            WIDTH
        }
    }
    fn top(&self) -> f32 {
        if self.mode == "layerName" {
            return 306.;
        }
        if self.mode == "md" {
            90.
        } else {
            100.
        }
    }
    fn capacity(&self) -> usize {
        if self.mode == "layerName" {
            return 2;
        }
        if self.mode == "md" {
            14
        } else if self.mode.starts_with("dav-") {
            8
        } else {
            16
        }
    }
    fn masked(&self) -> bool {
        self.mode == "dav-pass"
    }
    fn advance(&self, g: &Board, c: char) -> f32 {
        let ch = if self.masked() { '•' } else { c };
        g.width(ch.encode_utf8(&mut [0; 4]), SIZE, FONT)
    }

    // Limit work per keystroke on long documents. Prefer a paragraph boundary
    // so soft wraps do not shift when the caret moves by one character.
    fn rows(&self, g: &Board) -> (Vec<Range<usize>>, usize) {
        let mut start = self
            .text
            .ceil_char_boundary(self.cursor.saturating_sub(3500));
        if start > 0 {
            if let Some(i) = self.text[start..self.cursor].find('\n') {
                start += i + 1;
            }
            if let Some(first) = self.lines.first() {
                if first.source.start <= self.cursor
                    && self.cursor - first.source.start <= 3500
                    && self.text.is_char_boundary(first.source.start)
                {
                    start = start.min(first.source.start);
                }
            }
        }
        let end = self
            .text
            .floor_char_boundary((self.cursor + 2400).min(self.text.len()));
        let mut out = Vec::new();
        let mut p = start;
        for para in self.text[start..end].split('\n') {
            let mut begin = p;
            let mut width = 0.;
            let s = para.strip_suffix('\r').unwrap_or(para);
            for word in s.split_inclusive(' ') {
                if width > 0. && !self.masked() && width + g.width(word, SIZE, FONT) > self.width()
                {
                    out.push(begin..p);
                    begin = p;
                    width = 0.;
                }
                for c in word.chars() {
                    let w = self.advance(g, c);
                    if width + w > self.width() {
                        out.push(begin..p);
                        begin = p;
                        width = 0.;
                    }
                    width += w;
                    p += c.len_utf8();
                }
            }
            out.push(begin..p);
            p += 1 + (para.len() - s.len());
        }
        let cur = out
            .partition_point(|r| r.start <= self.cursor)
            .saturating_sub(1);
        (out, cur)
    }

    fn place(&self, g: &Board, r: &Range<usize>, x: f32) -> usize {
        r.start
            + nearest(
                g,
                &self.text[r.clone()],
                x - self.inset(),
                SIZE,
                self.masked(),
            )
    }

    pub fn index_at(&self, g: &Board, x: f32, y: f32) -> usize {
        let i = ((y - self.top()) / HEIGHT).max(0.) as usize;
        match self.lines.get(i) {
            Some(line) => self.place(g, &line.source, x),
            None => self.lines.last().map_or(0, |line| line.source.end),
        }
    }

    fn visible(&self, g: &Board, dragging: bool) -> Vec<Line> {
        let count = self.capacity();
        let (lines, cur) = if dragging && !self.lines.is_empty() {
            // Keep the paper still under the pen. The source hasn't changed.
            let lines: Vec<_> = self.lines.iter().map(|l| l.source.clone()).collect();
            let cur = lines
                .partition_point(|r| r.start <= self.cursor)
                .saturating_sub(1);
            (lines, cur)
        } else {
            self.rows(g)
        };
        let previous = self.lines.first().and_then(|first| {
            lines
                .binary_search_by_key(&first.source.start, |r| r.start)
                .ok()
        });
        let start = previous
            .filter(|&old| cur >= old && cur < old + count)
            .unwrap_or_else(|| cur.saturating_sub(count.saturating_sub(3)))
            .min(lines.len().saturating_sub(count));
        let selection = self.selection();
        lines
            .into_iter()
            .skip(start)
            .take(count)
            .enumerate()
            .map(|(i, source)| {
                let raw = &self.text[source.clone()];
                let label = if self.masked() {
                    "•".repeat(raw.chars().count())
                } else {
                    raw.to_owned()
                };
                let index = |at: usize| {
                    let local = at.saturating_sub(source.start).min(raw.len());
                    if self.masked() {
                        raw[..local].chars().count() * '•'.len_utf8()
                    } else {
                        local
                    }
                };
                let caret = (selection.is_empty() && i + start == cur).then(|| index(self.cursor));
                let selected = if selection.is_empty() {
                    0..0
                } else {
                    index(selection.start)..index(selection.end)
                };
                let newline = selection.contains(&source.end)
                    && self.text[source.end..].starts_with(['\n', '\r']);
                Line {
                    source,
                    label,
                    caret,
                    selected,
                    newline,
                }
            })
            .collect()
    }
}

impl Line {
    fn draw(&self, g: &mut Board, left: f32, y: f32) {
        let x = |at| left + g.width(&self.label[..at], SIZE, FONT);
        let caret = self.caret.map(x);
        // Fast E Ink text updates are 1-bit. Use inverse text, since a
        // translucent gray highlight disappears in that refresh mode.
        if !self.selected.is_empty() || self.newline {
            let r = &self.selected;
            let (highlight, right) = (x(r.start), x(r.end));
            let extra = if self.newline { 7. } else { 0. };
            g.fill(a(highlight, y + 1., right - highlight + extra, 27.), BLACK);
            g.text(&self.label[..r.start], left, y + 21., SIZE, FONT, BLACK);
            g.text(&self.label[r.clone()], highlight, y + 21., SIZE, FONT, 255);
            g.text(&self.label[r.end..], right, y + 21., SIZE, FONT, BLACK);
        } else {
            g.text(&self.label, left, y + 21., SIZE, FONT, BLACK);
        }
        if let Some(x) = caret {
            g.fill(a(x, y + 1., 1.6, 25.), BLACK)
        }
    }
}

impl App {
    pub fn move_row(&mut self, dy: isize) {
        let e = &mut self.entry;
        let (lines, cur) = e.rows(&self.board);
        let col = e.text[lines[cur].start..e.cursor]
            .chars()
            .map(|c| e.advance(&self.board, c))
            .sum::<f32>();
        let r = &lines[cur.saturating_add_signed(dy).min(lines.len() - 1)];
        e.cursor = e.place(&self.board, r, e.inset() + col);
        e.mark = None;
    }

    pub fn draw_input(&mut self) {
        let e = &mut self.entry;
        let g = &mut self.board;
        g.hit(
            a(
                e.inset() - 10.,
                e.top() - 6.,
                e.width() + 20.,
                HEIGHT * e.capacity() as f32 + 10.,
            ),
            "caret",
        );
        e.lines = e.visible(g, false);
        for (i, line) in e.lines.iter().enumerate() {
            line.draw(g, e.inset(), e.top() + HEIGHT * i as f32);
        }
    }

    pub fn type_rows(&mut self) -> bool {
        let Some(shift) = self.entry.frame else {
            return false;
        };
        if self.menu != "edit" || !self.msg.is_empty() {
            return false;
        }
        let e = &mut self.entry;
        let g = &mut self.board;
        let dragging = self
            .drag
            .as_ref()
            .is_some_and(|d| d.cmd.as_deref() == Some("caret"));
        let lines = e.visible(g, dragging);
        let n = e.lines.len().max(lines.len());
        let (mut top, mut bottom) = (n, 0);
        for i in 0..n {
            if lines.get(i) != e.lines.get(i) {
                top = top.min(i);
                bottom = i + 1;
            }
        }
        if bottom > 0 {
            let r = a(
                e.inset() - 6.,
                e.top() + HEIGHT * top as f32,
                e.width() + 12.,
                HEIGHT * (bottom - top) as f32,
            );
            g.fill(r, BG);
            for (i, line) in lines.iter().enumerate().take(bottom).skip(top) {
                line.draw(g, e.inset(), e.top() + HEIGHT * i as f32);
            }
            g.publish_region(r, 2);
        }
        if shift != e.shift && (e.mode != "md" || !self.vault.editor.symbols) {
            Self::letter_keys(g, e.shift, true);
            g.publish_region(a(16., 670., 712., 234.), 2);
        }
        e.lines = lines;
        e.frame = Some(e.shift);
        true
    }
}
