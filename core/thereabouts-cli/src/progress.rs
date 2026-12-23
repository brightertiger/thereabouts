//! Install progress on standard error: one redrawn line per transfer on a terminal, one
//! line per phase elsewhere. A failed write here never fails the install.
use crate::io::Io;
use std::time::{Duration, Instant};
use thereabouts_cli_core::lifecycle::{Event, REDRAW_MS};

/// The transfer whose line is being redrawn.
struct Live {
    name: String,
    total: u64,
    offset: u64,
    started: Instant,
    drawn: Option<Instant>,
    width: usize,
}
/// Reports the phases of one command; `--quiet` hides everything but warnings.
pub struct Progress<'a> {
    io: &'a mut dyn Io,
    quiet: bool,
    live: Option<Live>,
}
impl<'a> Progress<'a> {
    /// Report through the host's standard error.
    pub fn new(io: &'a mut dyn Io, quiet: bool) -> Self {
        Self {
            io,
            quiet,
            live: None,
        }
    }
    /// One line for a phase.
    pub(crate) fn say(&mut self, event: &Event) {
        if !self.quiet {
            self.warn(event);
        }
    }
    /// One line that `--quiet` keeps.
    pub(crate) fn warn(&mut self, event: &Event) {
        self.end();
        let _ = self.io.stderr(&format!("{event}\n"));
    }
    pub(crate) fn pause(&mut self, delay: Duration) {
        self.io.pause(delay);
    }
    /// A transfer starts or resumes at `offset`.
    pub(crate) fn begin(&mut self, name: &str, offset: u64, total: u64) {
        if self.quiet {
            return;
        }
        if !self.io.stderr_tty() {
            self.say(&Event::Download {
                name: name.into(),
                total,
                offset,
            });
            return;
        }
        self.live = Some(Live {
            name: name.into(),
            total,
            offset,
            started: Instant::now(),
            drawn: None,
            width: 0,
        });
        self.advance(offset);
    }
    /// `done` bytes of the current transfer are on disk.
    pub(crate) fn advance(&mut self, done: u64) {
        let Some(live) = &mut self.live else { return };
        if done < live.total
            && live
                .drawn
                .is_some_and(|at| at.elapsed() < Duration::from_millis(REDRAW_MS))
        {
            return;
        }
        let elapsed = u64::try_from(live.started.elapsed().as_millis()).unwrap_or(u64::MAX);
        let text = Event::Transfer {
            name: live.name.clone(),
            done,
            total: live.total,
            per_second: (done - live.offset).saturating_mul(1000) / elapsed.max(1),
        }
        .to_string();
        // Spaces cover a longer previous line; no control sequence beyond a return.
        let width = self.io.terminal_columns().saturating_sub(1);
        let text: String = text.chars().take(width).collect();
        let count = text.chars().count();
        let _ = self.io.stderr(&format!("\r{text:<0$}", live.width));
        live.width = count;
        live.drawn = Some(Instant::now());
    }
    /// Leave the redrawn line, so the next output starts on its own line.
    pub(crate) fn end(&mut self) {
        if self.live.take().is_some() {
            let _ = self.io.stderr("\n");
        }
    }
}
