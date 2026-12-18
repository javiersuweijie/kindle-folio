//! Optional live desktop transport. One writer, one viewer and an odd/even frame counter.
//! The constructor maps a private file created at its exact size by the desktop viewer.
//! Native refresh rectangles are copied as-is, avoiding full-page PNGs for pen motion.
use crate::Rect;
use std::cell::RefCell;
use std::fs::{File, OpenOptions};
use std::io::{self, BufReader};
use std::os::fd::{AsRawFd, FromRawFd};
use std::sync::atomic::{AtomicU32, Ordering};

const HEADER: usize = 64;
const SIZE: usize = HEADER + 1860 * 2480;
struct Panel(*mut u8);
impl Drop for Panel {
    fn drop(&mut self) {
        unsafe {
            libc::munmap(self.0.cast(), SIZE);
        }
    }
}
thread_local! {static PANEL:RefCell<Option<Panel>>=const{RefCell::new(None)};}
pub fn init() -> io::Result<()> {
    let Some(path) = std::env::var_os("FOLIO_PANEL") else {
        return Ok(());
    };
    let file = OpenOptions::new().read(true).write(true).open(path)?;
    let m = file.metadata()?;
    if !m.is_file() || m.len() != SIZE as u64 {
        return Err(io::Error::other("Invalid display buffer"));
    }
    // SAFETY: The viewer sizes its file once, before launching this process, and never truncates it.
    let ptr = unsafe {
        libc::mmap(
            std::ptr::null_mut(),
            SIZE,
            libc::PROT_READ | libc::PROT_WRITE,
            libc::MAP_SHARED,
            file.as_raw_fd(),
            0,
        )
    };
    if ptr == libc::MAP_FAILED {
        return Err(io::Error::last_os_error());
    }
    PANEL.with_borrow_mut(|p| *p = Some(Panel(ptr.cast())));
    Ok(())
}
pub fn live() -> bool {
    PANEL.with_borrow(|p| p.is_some())
}
pub fn publish(buf: &[u8], width: i32, height: i32, r: Rect) {
    PANEL.with_borrow(|p| {
        let Some(Panel(start)) = p else { return };
        if width <= 0
            || height <= 0
            || r.x < 0
            || r.y < 0
            || r.w <= 0
            || r.h <= 0
            || r.x + r.w > width
            || r.y + r.h > height
        {
            return;
        }
        let size = width as usize * height as usize;
        if size > SIZE - HEADER || size > buf.len() {
            return;
        }
        // SAFETY: mmap is page-aligned, this thread is the only writer, and all spans were checked.
        // The viewer discards snapshots taken during a refresh. Header is native little endian.
        unsafe {
            let seq = &*(*start as *const AtomicU32);
            seq.fetch_add(1, Ordering::AcqRel);
            (*start).add(4).cast::<i32>().write(width);
            (*start).add(8).cast::<i32>().write(height);
            for y in r.y..r.y + r.h {
                let i = y as usize * width as usize + r.x as usize;
                std::ptr::copy_nonoverlapping(
                    buf.as_ptr().add(i),
                    (*start).add(HEADER + i),
                    r.w as usize,
                );
            }
            seq.fetch_add(1, Ordering::Release);
        }
    });
}
pub fn input() -> io::Result<File> {
    // SAFETY: duplicate stdin into an owned descriptor. No /dev/stdin path required on Darwin.
    let fd = unsafe { libc::dup(libc::STDIN_FILENO) };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(unsafe { File::from_raw_fd(fd) })
}
pub fn ready(script: Option<&BufReader<File>>, timeout: i32) -> bool {
    let Some(reader) = script else { return true };
    if !reader.buffer().is_empty() {
        return true;
    }
    let mut f = libc::pollfd {
        fd: reader.get_ref().as_raw_fd(),
        events: libc::POLLIN,
        revents: 0,
    };
    // SAFETY: poll only touches this descriptor record. A hangup also wakes the reader to deliver EOF.
    unsafe { libc::poll(&mut f, 1, timeout.clamp(0, 40)) > 0 }
}

// Darwin's monotonic clock advances during system sleep, uptime does not.
// Comparing the two avoids treating app stalls or wall-clock changes as
// wakes. This works with existing AppKit hosts after an editor-only update.
#[cfg(target_os = "macos")]
#[derive(Default)]
pub struct WakeClock(Option<Duration>);

#[cfg(target_os = "macos")]
use std::time::Duration;

#[cfg(target_os = "macos")]
impl WakeClock {
    pub fn resumed(&mut self) -> bool {
        fn read(id: libc::clockid_t) -> Option<Duration> {
            let mut t = libc::timespec {
                tv_sec: 0,
                tv_nsec: 0,
            };
            // SAFETY: t is valid writable storage for the duration of the call.
            (unsafe { libc::clock_gettime(id, &mut t) } == 0)
                .then(|| Duration::new(t.tv_sec as u64, t.tv_nsec as u32))
        }
        let (Some(uptime), Some(elapsed)) = (
            read(libc::CLOCK_UPTIME_RAW),
            read(libc::CLOCK_MONOTONIC_RAW),
        ) else {
            return false;
        };
        let slept = elapsed.saturating_sub(uptime);
        self.0
            .replace(slept)
            .is_some_and(|old| slept.saturating_sub(old) > Duration::from_millis(500))
    }
}
