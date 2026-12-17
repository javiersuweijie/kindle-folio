use super::*;
mod cache;
pub use cache::PageCache;
use hayro::{
    hayro_interpret::util::TransformExt,
    hayro_syntax::{
        object::{Array, Dict, MaybeRef, Name, Object, ObjectIdentifier},
        Pdf,
    },
    kurbo::Point,
};
use std::collections::HashMap;
type PageLayout = (Area, Vec<(Area, usize)>, Vec<(Area, String)>);
pub struct Paper {
    pub pix: tiny_skia::Pixmap,
    pub area: Area,
    pub links: Vec<(Area, usize)>,
    pub web: Vec<(Area, String)>,
}
pub struct Document {
    pub doc: Pdf,
    ids: HashMap<ObjectIdentifier, usize>,
    names: HashMap<Vec<u8>, usize>,
}
fn target(o: Object, ids: &HashMap<ObjectIdentifier, usize>, depth: u8) -> Option<usize> {
    if depth > 6 {
        return None;
    }
    match o {
        Object::Dict(d) => target(d.get("D")?, ids, depth + 1),
        Object::Array(a) => match a.raw_iter().next()? {
            MaybeRef::Ref(id) => ids.get(&ObjectIdentifier::from(id)).copied(),
            MaybeRef::NotRef(Object::Number(n)) => usize::try_from(n.as_i64()).ok(),
            _ => None,
        },
        _ => None,
    }
}
fn key(o: Object) -> Option<Vec<u8>> {
    match o {
        Object::Name(n) => {
            let s: &[u8] = n.as_ref();
            Some(s.to_vec())
        }
        Object::String(s) => Some(s.as_bytes().to_vec()),
        _ => None,
    }
}
impl Document {
    pub fn open(path: &Path) -> R<Self> {
        let doc = Pdf::new(fs::read(path)?)
            .map_err(|_| "Unable to read PDF. Check its password or file format.")?;
        if doc.pages().is_empty() {
            return Err("PDF contains no pages".into());
        }
        let ids = doc
            .pages()
            .iter()
            .enumerate()
            .filter_map(|(i, p)| Some((p.raw().obj_id()?, i)))
            .collect();
        let mut names = HashMap::new();
        let x = doc.xref();
        if let Some(tree) = x
            .get::<Dict>(x.root_id())
            .and_then(|d| d.get::<Dict>("Names"))
            .and_then(|d| d.get::<Dict>("Dests"))
        {
            let mut todo = vec![tree];
            for _ in 0..4096 {
                let Some(node) = todo.pop() else { break };
                if let Some(arr) = node.get::<Array>("Names") {
                    let mut it = arr.iter::<Object>();
                    while let (Some(k), Some(v)) = (it.next(), it.next()) {
                        if let (Some(name), Some(page)) = (key(k), target(v, &ids, 0)) {
                            names.insert(name, page);
                        }
                    }
                }
                if let Some(kids) = node.get::<Array>("Kids") {
                    todo.extend(
                        kids.iter::<Dict>()
                            .take(4096usize.saturating_sub(todo.len())),
                    )
                }
            }
        }
        Ok(Self { doc, ids, names })
    }
    fn dest(&self, d: Dict) -> Option<usize> {
        let sub = d.get::<Name>("Subtype")?;
        if sub.as_ref() != b"Link" {
            return None;
        }
        let obj = d.get::<Object>("Dest").or_else(|| {
            let action = d.get::<Dict>("A")?;
            if action.get::<Name>("S")?.as_ref() != b"GoTo" {
                return None;
            }
            action.get("D")
        })?;
        let i = target(obj.clone(), &self.ids, 0).or_else(|| {
            let k = key(obj)?;
            self.names.get(&k).copied().or_else(|| {
                let x = self.doc.xref();
                let old = x.get::<Dict>(x.root_id())?.get::<Dict>("Dests")?;
                target(old.get(k)?, &self.ids, 0)
            })
        })?;
        (i < self.doc.pages().len()).then_some(i)
    }
    fn website(d: &Dict) -> Option<String> {
        if d.get::<Name>("Subtype")?.as_ref() != b"Link" {
            return None;
        }
        let action = d.get::<Dict>("A")?;
        if action.get::<Name>("S")?.as_ref() != b"URI" {
            return None;
        }
        let raw = key(action.get("URI")?)?;
        let url = url::Url::parse(std::str::from_utf8(&raw).ok()?).ok()?;
        (matches!(url.scheme(), "https" | "http")
            && url.has_host()
            && url.username().is_empty()
            && url.password().is_none())
        .then(|| url.to_string())
    }
    fn layout(&self, i: usize) -> R<PageLayout> {
        let page = self.doc.pages().get(i).ok_or("Page not found")?;
        let (w, h) = page.render_dimensions();
        if !w.is_finite() || !h.is_finite() || w <= 0. || h <= 0. {
            return Err("Invalid page dimensions".into());
        }
        let s = (716. / w).min(765. / h);
        let bounds = a(372. - s * w / 2., 466.5 - s * h / 2., w * s, h * s);
        let mut links = vec![];
        let mut web = vec![];
        let tf = page.initial_transform(true).to_kurbo();
        let project = |x: f32, y: f32| {
            let p = tf * Point::new(x as f64, y as f64);
            (bounds.x + p.x as f32 * s, bounds.y + p.y as f32 * s)
        };
        if let Some(ann) = page.raw().get::<Array>("Annots") {
            for d in ann.iter::<Dict>() {
                if let Some(coords) = d.get::<Array>("Rect") {
                    let xy: Vec<_> = coords.iter::<f32>().take(4).collect();
                    if let &[x, y, u, v] = xy.as_slice() {
                        let (x, y) = project(x, y);
                        let (u, v) = project(u, v);
                        let r = Area::between(x, y, u, v);
                        if r.intersects(bounds) && r.w > 0. && r.h > 0. {
                            if let Some(dest) = self.dest(d.clone()) {
                                links.push((r, dest))
                            } else if let Some(url) = Self::website(&d) {
                                web.push((r, url))
                            }
                        }
                    }
                }
            }
        }
        Ok((bounds, links, web))
    }
    pub fn render(&self, i: usize) -> R<Paper> {
        let (area, links, web) = self.layout(i)?;
        let page = &self.doc.pages()[i];
        let scale = K * area.w / page.render_dimensions().0;
        let px = hayro::render(
            page,
            &hayro::RenderCache::new(),
            &Default::default(),
            &Default::default(),
            &hayro::PixmapSettings {
                x_scale: scale,
                y_scale: scale,
                bg_color: hayro::vello_cpu::color::palette::css::WHITE,
            },
        );
        let size = tiny_skia::IntSize::from_wh(px.width() as u32, px.height() as u32)
            .ok_or("Empty PDF")?;
        let pix = tiny_skia::Pixmap::from_vec(px.data_as_u8_slice().to_vec(), size)
            .ok_or("PDF rendering failed")?;
        Ok(Paper {
            area,
            pix,
            links,
            web,
        })
    }
}
// Write one compressed, grayscale raster at a time and keep internal planner navigation.
pub fn export(book: &Book) -> R<PathBuf> {
    use std::io::{BufWriter, Seek, Write};
    let doc = if book.pdf.is_empty() {
        None
    } else {
        Some(Document::open(&root().join("documents").join(&book.pdf))?)
    };
    let mut canvas = Board::new();
    let out = root()
        .join("PDFs")
        .join(format!("{} - {}.pdf", store::slug(&book.title), stamp()));
    let temp = out.with_extension("partial");
    let mut writer = BufWriter::new(fs::File::create(&temp)?);
    let n = book.pages.len();
    let mut offsets = vec![];
    macro_rules! obj {
        ($i:expr) => {{
            offsets.push(writer.stream_position()?);
            writeln!(writer, "{} 0 obj", $i)?;
        }};
    }
    writeln!(writer, "%PDF-1.7")?;
    obj!(1);
    writeln!(writer, "<< /Type /Catalog /Pages 2 0 R >>\nendobj")?;
    obj!(2);
    write!(writer, "<< /Type /Pages /Count {n} /Kids [")?;
    for i in 0..n {
        write!(writer, "{} 0 R ", 3 + i * 3)?
    }
    writeln!(writer, "] >>\nendobj")?;
    let mut temp_book = book.clone();
    for (i, page) in book.pages.iter().enumerate() {
        temp_book.pos = i;
        let paper = match (&doc, page.pdf) {
            (Some(d), Some(index)) => Some(d.render(index)?),
            _ => None,
        };
        canvas.page(&temp_book, paper.as_ref(), View::default());
        let id = 3 + i * 3;
        obj!(id);
        write!(writer,"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 744 992] /Resources << /XObject << /Im {} 0 R >> >> /Contents {} 0 R /Annots [",id+2,id+1)?;
        if let Some(p) = paper {
            for (r, url) in p.web {
                let hex: String = url.as_bytes().iter().map(|b| format!("{b:02x}")).collect();
                write!(writer,"<< /Type /Annot /Subtype /Link /Rect [{:.3} {:.3} {:.3} {:.3}] /Border [0 0 0] /A << /S /URI /URI <{hex}> >> >> ",r.x,992.-r.y-r.h,r.x+r.w,992.-r.y)?;
            }
            for (r, target) in p.links {
                write!(writer,"<< /Type /Annot /Subtype /Link /Rect [{:.3} {:.3} {:.3} {:.3}] /Border [0 0 0] /Dest [{} 0 R /Fit] >> ",r.x,992.-r.y-r.h,r.x+r.w,992.-r.y,3+target*3)?;
            }
        }
        writeln!(writer, "] >>\nendobj")?;
        let stream = "q 744 0 0 992 0 0 cm /Im Do Q\n";
        obj!(id + 1);
        writeln!(
            writer,
            "<< /Length {} >>\nstream\n{stream}endstream\nendobj",
            stream.len()
        )?;
        let mut encoder = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::fast());
        let mut row = vec![0; W as usize];
        for line in canvas.pix.data().chunks_exact(W as usize * 4) {
            for (out, c) in row.iter_mut().zip(line.chunks_exact(4)) {
                *out = ((c[0] as u16 * 77 + c[1] as u16 * 150 + c[2] as u16 * 29) >> 8) as u8
            }
            encoder.write_all(&row)?
        }
        let img = encoder.finish()?;
        obj!(id + 2);
        writeln!(writer,"<< /Type /XObject /Subtype /Image /Width {W} /Height {H} /ColorSpace /DeviceGray /BitsPerComponent 8 /Filter /FlateDecode /Length {} >>\nstream",img.len())?;
        writer.write_all(&img)?;
        writeln!(writer, "\nendstream\nendobj")?;
    }
    let pos = writer.stream_position()?;
    let size = offsets.len() + 1;
    writeln!(writer, "xref\n0 {size}\n0000000000 65535 f ")?;
    for offset in offsets {
        writeln!(writer, "{offset:010} 00000 n ")?
    }
    writeln!(
        writer,
        "trailer\n<< /Size {size} /Root 1 0 R >>\nstartxref\n{pos}\n%%EOF"
    )?;
    writer.flush()?;
    drop(writer);
    fs::rename(temp, &out)?;
    Ok(out)
}
