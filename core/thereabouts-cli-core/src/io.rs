//! Host-owned streams and temporary storage; policy performs no system calls.
use std::io;
/// Temporary backing storage for tabular NDJSON, released on drop.
pub trait Temporary: io::Read + io::Write + io::Seek {}
impl<T: io::Read + io::Write + io::Seek> Temporary for T {}
/// A host-lent address parser: text in, `(label, value)` parts out.
pub type Parser = Box<dyn FnMut(&str) -> crate::error::Result<Vec<(String, String)>>>;
/// Host interface used by both the native process and embedded CLI tests.
pub trait Io {
    /// Consume one input line; zero means EOF.
    fn read_line(&mut self, line: &mut String) -> io::Result<usize>;
    /// Append one input line as raw bytes, so batches can reject a badly encoded row
    /// alone. Hosts that only read text fail the batch on such a line instead.
    fn read_line_bytes(&mut self, line: &mut Vec<u8>) -> io::Result<usize> {
        let mut text = String::new();
        let size = self.read_line(&mut text)?;
        line.extend_from_slice(text.as_bytes());
        Ok(size)
    }
    /// Write result bytes.
    fn stdout(&mut self, value: &str) -> io::Result<()>;
    /// Write diagnostics or confirmation prompts.
    fn stderr(&mut self, value: &str) -> io::Result<()>;
    /// Read one host environment variable.
    fn env(&self, key: &str) -> Option<String>;
    /// Whether standard input supports an interactive confirmation.
    fn stdin_tty(&self) -> bool;
    /// Whether default output should be a human table.
    fn stdout_tty(&self) -> bool;
    /// Whether standard error is a terminal, where a progress line can be redrawn.
    fn stderr_tty(&self) -> bool {
        false
    }
    /// Wait before resuming a dropped download; tests can skip the wait.
    fn pause(&mut self, delay: std::time::Duration) {
        std::thread::sleep(delay);
    }
    /// Terminal width supplied by the host; tests can set COLUMNS without a real TTY.
    fn terminal_columns(&self) -> usize {
        self.env("COLUMNS")
            .and_then(|v| v.parse().ok())
            .filter(|n| (1..=10_000).contains(n))
            .unwrap_or(80)
    }
    /// Create seekable temporary storage; the host removes it when dropped.
    fn temporary(&mut self) -> io::Result<Box<dyn Temporary>>;
    /// Optional host-owned MCP server; the native library has no Python SDK dependency.
    fn mcp(&mut self, _root: &std::path::Path) -> crate::error::Result<i32> {
        Err(crate::error::Error::Usage(
            "MCP requires the Python host with thereabouts[mcp] installed".into(),
        ))
    }
    /// Optional host-owned address parser for `standardize`: `model` is None for the
    /// default model. None when the host has no parser.
    fn parser(&mut self, _model: Option<&str>) -> Option<crate::error::Result<Parser>> {
        None
    }
}
