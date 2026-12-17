// Only cache the original paper and link geometry. Ink, selections and the
// camera stay in the editor and are applied afresh on every page turn.
use super::*;
use std::sync::Arc;
use std::thread::JoinHandle;

struct Loading {
    // Cleared when the source document is discarded. Never join a different
    // page on the UI thread, even when switching to a different notebook.
    page: Option<usize>,
    task: JoinHandle<Option<Paper>>,
}

#[derive(Default)]
pub struct PageCache {
    source: String,
    document: Option<Arc<Document>>,
    current: Option<usize>,
    neighbors: [Option<usize>; 2],
    pending: [Option<usize>; 2],
    ready: Vec<(usize, Paper)>,
    loading: Option<Loading>,
}

impl PageCache {
    pub fn clear(&mut self) {
        if let Some(job) = &mut self.loading {
            job.page = None;
        }
        self.current = None;
        self.neighbors = [None; 2];
        self.pending = [None; 2];
        self.ready.clear();
        self.document = None;
        self.source.clear();
    }

    pub fn open(&mut self, source: &str, doc: Document) {
        self.clear();
        self.source = source.to_owned();
        self.document = Some(Arc::new(doc));
    }

    fn keep(&mut self, i: usize, paper: Paper) {
        if self.neighbors.contains(&Some(i)) && !self.ready.iter().any(|(n, _)| *n == i) {
            self.ready.push((i, paper));
        }
    }

    pub fn show(&mut self, book: &Book, visible: &mut Option<Paper>) -> R<()> {
        if self.source != book.pdf {
            self.clear();
        }
        let page = book.pages[book.pos].pdf;
        let mut neighbors = [
            book.pages.get(book.pos + 1).and_then(|p| p.pdf),
            book.pos.checked_sub(1).and_then(|n| book.pages[n].pdf),
        ];
        // Favor the direction of travel after a backwards jump. Respect
        // inserted notebook pages and nonconsecutive PDF page mappings.
        if self.current.zip(page).is_some_and(|(old, new)| old > new) {
            neighbors.reverse();
        }
        self.neighbors = neighbors.map(|n| n.filter(|i| Some(*i) != page));
        self.pending = self.neighbors;
        self.ready
            .retain(|(n, _)| Some(*n) == page || self.neighbors.contains(&Some(*n)));
        if page.is_some() && self.current == page && visible.is_some() {
            return Ok(());
        }

        let hit = self
            .ready
            .iter()
            .position(|(n, _)| Some(*n) == page)
            .map(|at| self.ready.swap_remove(at).1);
        if let (Some(index), Some(old)) = (self.current.take(), visible.take()) {
            self.keep(index, old);
        }
        let Some(i) = page else { return Ok(()) };
        if self.document.is_none() {
            let doc = Document::open(&root().join("documents").join(&book.pdf))?;
            self.document = Some(Arc::new(doc));
            self.source.clone_from(&book.pdf);
        }
        // Reuse an in-flight render only if the user actually requested it.
        let rendered = hit.or_else(|| {
            if self.loading.as_ref()?.page != Some(i) {
                return None;
            }
            self.loading.take()?.task.join().ok().flatten()
        });
        *visible = Some(match rendered {
            Some(paper) => paper,
            None => {
                // Avoid holding the previous page across a cold render when
                // memory is tight, even at the end of a two-page document.
                #[cfg(feature = "kindle")]
                if !self.ready.is_empty() && !memory_available() {
                    self.ready.clear();
                    self.pending = [None; 2];
                }
                self.document.as_ref().unwrap().render(i)?
            }
        });
        self.current = Some(i);
        Ok(())
    }

    // Called after publication and from idle ticks. There is at most one
    // background render. A failed prediction never dirties the display.
    pub fn idle(&mut self) {
        if let Some(job) = &self.loading {
            if !job.task.is_finished() {
                return;
            }
            let job = self.loading.take().unwrap();
            if let (Some(i), Ok(Some(paper))) = (job.page, job.task.join()) {
                self.keep(i, paper);
            }
        }
        if self.current.is_none() {
            return;
        }
        let Some(doc) = &self.document else { return };
        for next in &mut self.pending {
            let Some(i) = next.take() else { continue };
            if self.ready.iter().any(|(n, _)| *n == i) {
                continue;
            }
            // A full 1790 x 1912 RGBA page costs at most 13.1 MiB. Leave
            // memory for the renderer's scratch space and the Kindle UI.
            #[cfg(feature = "kindle")]
            if !memory_available() {
                self.pending = [None; 2];
                self.ready.clear();
                return;
            }
            let doc = Arc::clone(doc);
            if let Ok(task) = std::thread::Builder::new()
                .name("folio-pdf".into())
                .stack_size(4 * 1024 * 1024)
                .spawn(move || {
                    #[cfg(feature = "kindle")]
                    unsafe {
                        libc::nice(8);
                    }
                    doc.render(i).ok()
                })
            {
                self.loading = Some(Loading {
                    page: Some(i),
                    task,
                });
            }
            return;
        }
    }
}

#[cfg(feature = "kindle")]
fn memory_available() -> bool {
    fs::read_to_string("/proc/meminfo").is_ok_and(|info| {
        info.lines()
            .find_map(|line| {
                line.strip_prefix("MemAvailable:")?
                    .split_whitespace()
                    .next()?
                    .parse::<u64>()
                    .ok()
            })
            .is_some_and(|kib| kib >= 128 * 1024)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn planner() -> Document {
        Document::open(&Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/Folio-One-Week.pdf"))
            .unwrap()
    }

    fn drain(cache: &mut PageCache) {
        let start = Instant::now();
        loop {
            cache.idle();
            if cache.loading.is_none() {
                break;
            }
            assert!(start.elapsed() < Duration::from_secs(30));
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn buffers_follow_book_order_without_repainting_or_reusing_stale_paper() {
        let mut book = Book::new("PDFs", "Planner");
        book.pdf = "planner.pdf".into();
        book.pages = [Some(0), Some(4), Some(2), None, Some(9)]
            .map(|pdf| Page {
                pdf,
                ..Page::default()
            })
            .into();
        let mut cache = PageCache::default();
        cache.open(&book.pdf, planner());
        let mut visible = None;
        book.pos = 1;
        cache.show(&book, &mut visible).unwrap();
        let first = visible.as_ref().unwrap().pix.data().as_ptr();
        cache.idle();
        assert_eq!(cache.loading.as_ref().unwrap().page, Some(2));
        drain(&mut cache);
        assert_eq!(cache.ready.len(), 2);
        let warmed = cache
            .ready
            .iter()
            .find(|(n, _)| *n == 0)
            .unwrap()
            .1
            .pix
            .data()
            .as_ptr();
        book.pos = 0;
        cache.show(&book, &mut visible).unwrap();
        assert_eq!(visible.as_ref().unwrap().pix.data().as_ptr(), warmed);
        assert_eq!(visible.as_ref().unwrap().links.len(), 18);
        assert_eq!(cache.ready.len(), 1);
        book.pos = 1;
        cache.show(&book, &mut visible).unwrap();
        assert_eq!(visible.as_ref().unwrap().pix.data().as_ptr(), first);
        cache.idle();
        // An immediate turn consumes this same job.
        book.pos = 2;
        cache.show(&book, &mut visible).unwrap();
        assert!(cache.loading.is_none());
        assert_eq!(cache.ready.len(), 1);
        book.pos = 3;
        cache.show(&book, &mut visible).unwrap();
        assert!(visible.is_none());
        book.pos = 0;
        cache.show(&book, &mut visible).unwrap();
        cache.idle();
        assert!(cache.loading.is_some());
        cache
            .show(&Book::new("Notes", "Empty"), &mut visible)
            .unwrap();
        assert!(visible.is_none());
        drain(&mut cache);
        assert!(cache.document.is_none());
        assert!(cache.ready.is_empty());
    }
}
