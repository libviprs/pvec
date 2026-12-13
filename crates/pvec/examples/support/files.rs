use pvec_container::source::{ReadAt, SourceError};
use std::os::unix::fs::FileExt;

pub struct FileAt(pub std::fs::File);

impl ReadAt for FileAt {
    fn read_at(&self, buf: &mut [u8], offset: u64) -> Result<usize, SourceError> {
        FileExt::read_at(&self.0, buf, offset).map_err(|e| SourceError::Io(e.to_string()))
    }
}

pub fn peak_rss_kib() -> u64 {
    let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    status
        .lines()
        .find_map(|l| l.strip_prefix("VmHWM:"))
        .and_then(|v| v.trim().trim_end_matches("kB").trim().parse().ok())
        .unwrap_or(0)
}
