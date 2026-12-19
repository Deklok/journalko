const BOM: &[u8] = b"\xEF\xBB\xBF";

/// The most bytes held while waiting for a line ending. A longer line is discarded.
pub const MAX_LINE: usize = 1 << 20;

/// The most spare room `pending` keeps between pushes.
const KEPT_CAPACITY: usize = 64 * 1024;

/// One complete line and where it ends in the file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    /// Offset in the file just past this line's `\n`.
    pub end: u64,
    pub text: String,
}

/// Turns arbitrary byte chunks from a log file into complete lines.
///
/// Bytes are kept undecoded until a whole line is available, so a multibyte
/// character split across two reads survives. Every byte counts toward the offsets,
/// including a BOM, line endings and discarded oversized lines.
pub struct LineBuffer {
    pending: Vec<u8>,
    /// File offset of `pending[0]`.
    base: u64,
    at_start: bool,
    /// Inside an oversized line: discard up to and including the next `\n`.
    skipping: bool,
    dropped: u64,
}

impl LineBuffer {
    pub fn new() -> Self {
        Self::at(0)
    }

    /// For a read that starts at `offset`; a BOM is expected only at 0.
    pub fn at(offset: u64) -> Self {
        Self { pending: Vec::new(), base: offset, at_start: offset == 0, skipping: false, dropped: 0 }
    }

    /// Appends `bytes` and returns every line completed by them, without line endings, each with
    /// the offset it ends at.
    pub fn push_lines(&mut self, bytes: &[u8]) -> Vec<Line> {
        self.pending.extend_from_slice(bytes);

        if self.at_start {
            if self.pending.starts_with(BOM) {
                self.pending.drain(..BOM.len());
                self.base += BOM.len() as u64;
                self.at_start = false;
            } else if BOM.starts_with(&self.pending) {
                // Could still become a BOM; wait for more bytes.
                return Vec::new();
            } else {
                self.at_start = false;
            }
        }

        let mut lines = Vec::new();
        let mut start = 0;
        while let Some(offset) = self.pending[start..].iter().position(|&b| b == b'\n') {
            let end = start + offset;
            if self.skipping {
                self.skipping = false;
            } else {
                let mut line = &self.pending[start..end];
                if line.last() == Some(&b'\r') {
                    line = &line[..line.len() - 1];
                }
                lines.push(Line {
                    end: self.base + end as u64 + 1,
                    text: String::from_utf8_lossy(line).into_owned(),
                });
            }
            start = end + 1;
        }
        self.pending.drain(..start);
        self.base += start as u64;

        if self.skipping || self.pending.len() > MAX_LINE {
            if !self.skipping {
                self.skipping = true;
                self.dropped += 1;
            }
            self.base += self.pending.len() as u64;
            self.pending.clear();
        }
        // A late start reads a whole session in one push; without this its size stays allocated for the run.
        self.pending.shrink_to(KEPT_CAPACITY);
        lines
    }

    pub fn dropped(&self) -> u64 {
        self.dropped
    }
}

impl Default for LineBuffer {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(lines: Vec<Line>) -> Vec<String> {
        lines.into_iter().map(|l| l.text).collect()
    }

    #[test]
    fn strips_bom_and_crlf() {
        let mut b = LineBuffer::new();
        assert_eq!(texts(b.push_lines(b"\xEF\xBB\xBFLog file open\r\nsecond\r\n")), vec!["Log file open", "second"]);
    }
    #[test]
    fn holds_a_partial_line_until_it_is_complete() {
        let mut b = LineBuffer::new();
        assert_eq!(texts(b.push_lines(b"one\r\ntw")), vec!["one"]);
        assert_eq!(texts(b.push_lines(b"o\r\n")), vec!["two"]);
    }
    #[test]
    fn a_multibyte_char_split_across_reads_survives() {
        let mut b = LineBuffer::new();
        assert!(b.push_lines(&"Tuc\u{e1}n".as_bytes()[..4]).is_empty());   // cut inside the 2-byte 'á'
        assert_eq!(texts(b.push_lines(&[&"Tuc\u{e1}n".as_bytes()[4..], b"\n"].concat())), vec!["Tuc\u{e1}n"]);
    }
    #[test]
    fn invalid_utf8_is_replaced_not_fatal() {
        let mut b = LineBuffer::new();
        assert_eq!(texts(b.push_lines(b"a\xFFb\n")), vec!["a\u{FFFD}b"]);
    }
    #[test]
    fn a_buffer_at_zero_expects_a_bom_even_after_another_buffer_held_a_partial_line() {
        let mut old = LineBuffer::at(0);
        old.push_lines(b"half");
        let mut b = LineBuffer::at(0);
        assert_eq!(texts(b.push_lines(b"\xEF\xBB\xBFnew\n")), vec!["new"]);
    }
    #[test]
    fn a_bom_split_across_pushes_is_stripped() {
        let mut b = LineBuffer::new();
        assert!(b.push_lines(b"\xEF\xBB").is_empty());
        assert_eq!(texts(b.push_lines(b"\xBFone\n")), vec!["one"]);
    }
    #[test]
    fn cr_and_lf_split_across_pushes() {
        let mut b = LineBuffer::new();
        assert!(b.push_lines(b"one\r").is_empty());
        assert_eq!(texts(b.push_lines(b"\ntwo\r\n")), vec!["one", "two"]);
    }
    #[test]
    fn a_lone_cr_inside_a_line_is_kept() {
        let mut b = LineBuffer::new();
        assert_eq!(texts(b.push_lines(b"a\rb\n")), vec!["a\rb"]);
    }
    #[test]
    fn an_empty_push_yields_nothing_and_changes_nothing() {
        let mut b = LineBuffer::new();
        assert!(b.push_lines(b"").is_empty());
        assert_eq!(texts(b.push_lines(b"\xEF\xBB\xBFone\n")), vec!["one"]);
        assert!(b.push_lines(b"").is_empty());
        assert_eq!(texts(b.push_lines(b"two\n")), vec!["two"]);
    }
    #[test]
    fn a_whole_log_file_in_one_push_is_fast() {
        let mut input = Vec::new();
        for i in 0..20_000 {
            input.extend_from_slice(format!("line {i:05} {}\r\n", "x".repeat(150)).as_bytes());
        }
        let mut b = LineBuffer::new();
        let start = std::time::Instant::now();
        let lines = b.push_lines(&input);
        let took = start.elapsed();
        assert_eq!(lines.len(), 20_000);
        assert!(lines[0].text.starts_with("line 00000 "));
        assert!(lines[19_999].text.starts_with("line 19999 "));
        assert!(took < std::time::Duration::from_secs(2), "push took {took:?}");
    }
    #[test]
    fn offsets_count_the_bom_and_crlf() {
        let mut b = LineBuffer::at(0);
        assert_eq!(b.push_lines(b"\xEF\xBB\xBFab\r\ncd\n"),
            vec![Line { end: 7, text: "ab".into() }, Line { end: 10, text: "cd".into() }]);
    }
    #[test]
    fn a_buffer_started_mid_file_counts_from_its_offset() {
        assert_eq!(LineBuffer::at(100).push_lines(b"ab\n"), vec![Line { end: 103, text: "ab".into() }]);
    }
    #[test]
    fn a_line_split_across_pushes_gets_one_end_offset() {
        let mut b = LineBuffer::at(0);
        assert!(b.push_lines(b"ab").is_empty());
        assert_eq!(b.push_lines(b"c\r\n"), vec![Line { end: 5, text: "abc".into() }]);
    }
    #[test]
    fn an_oversized_line_is_dropped_and_the_next_line_survives() {
        let mut b = LineBuffer::at(0);
        assert!(b.push_lines(&vec![b'a'; MAX_LINE + 10]).is_empty());
        assert_eq!(b.push_lines(b"tail\nok\n"), vec![Line { end: (MAX_LINE + 18) as u64, text: "ok".into() }]);
        assert_eq!(b.dropped(), 1);
    }
    #[test]
    fn mem_late_a_large_read_leaves_no_large_buffer_behind() {
        let mut b = LineBuffer::at(0);
        let session = format!("{}half a line", "a log line the app reads and drops\r\n".repeat(200_000));
        assert_eq!(b.push_lines(session.as_bytes()).len(), 200_000);
        assert!(b.pending.capacity() <= KEPT_CAPACITY, "MEM-late: {} bytes kept after a {} byte read", b.pending.capacity(), session.len());
        assert_eq!(b.push_lines(b"\n"), vec![Line { end: session.len() as u64 + 1, text: "half a line".into() }]);
    }
}
