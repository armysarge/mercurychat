//! The radio's serial line (M5 Task 11e) as a [`Port`].

use super::server::{Port, Reply};
use serialport::{ClearBuffer, SerialPort};
use std::io::{self, Read, Write};
use std::time::{Duration, Instant};

/// How long to wait for a reply, and for the rest of one once it has begun.
const REPLY_WAIT: Duration = Duration::from_millis(600);
const IDLE_GAP: Duration = Duration::from_millis(40);
/// At most this many reads to empty what is left of an earlier reply.
const DRAIN_READS: usize = 8;

pub struct SerialRadio {
    port: Box<dyn SerialPort>,
}

impl SerialRadio {
    /// Open `path` (`COM3`, `/dev/ttyUSB0`) at `baud`, 8N1 with no flow control.
    pub fn open(path: &str, baud: u32) -> io::Result<SerialRadio> {
        let port = serialport::new(path, baud)
            .timeout(Duration::from_millis(20))
            .open()
            .map_err(|e| io::Error::other(format!("{path}: {e}")))?;
        Ok(SerialRadio { port })
    }
}

impl Port for SerialRadio {
    fn transact(&mut self, cmd: &[u8], reply: Reply) -> io::Result<Vec<u8>> {
        self.port.clear(ClearBuffer::Input).map_err(io::Error::other)?;
        // The IC-7300's USB driver keeps bytes the clear should have dropped (a
        // late `FB FD`), so read away whatever is still waiting.
        let port = &mut self.port;
        let pending = port.bytes_to_read().map_err(io::Error::other)?;
        if pending > 0 {
            drain(pending, |buf| {
                let n = port.read(buf)?;
                Ok((n, port.bytes_to_read().map_err(io::Error::other)?))
            })?;
        }
        self.port.write_all(cmd)?;
        self.port.flush()?;
        let want = match reply {
            Reply::None => return Ok(vec![]),
            Reply::Bytes(n) => n,
        };
        let mut got = Vec::new();
        let mut buf = [0u8; 64];
        let start = Instant::now();
        let mut last = Instant::now();
        loop {
            match self.port.read(&mut buf) {
                Ok(n) if n > 0 => {
                    got.extend_from_slice(&buf[..n]);
                    last = Instant::now();
                }
                Ok(_) => {}
                Err(e) if e.kind() == io::ErrorKind::TimedOut => {}
                Err(e) => return Err(e),
            }
            // Enough, and quiet: the echo (if any) and the reply are both in.
            if got.len() >= want && last.elapsed() >= IDLE_GAP {
                return Ok(got);
            }
            if start.elapsed() >= REPLY_WAIT {
                return if got.len() >= want {
                    Ok(got)
                } else {
                    Err(io::Error::new(io::ErrorKind::TimedOut, "the radio did not answer"))
                };
            }
        }
    }
}

/// Read and drop `pending` bytes, and any that arrive meanwhile, in at most
/// [`DRAIN_READS`] reads. `read` returns the bytes it read and how many are
/// still waiting. A timeout ends it quietly: nothing is left to read.
fn drain(mut pending: u32, mut read: impl FnMut(&mut [u8]) -> io::Result<(usize, u32)>) -> io::Result<()> {
    let mut buf = [0u8; 64];
    for _ in 0..DRAIN_READS {
        if pending == 0 {
            break;
        }
        match read(&mut buf) {
            Ok((0, _)) => break,
            Ok((_, still)) => pending = still,
            Err(e) if e.kind() == io::ErrorKind::TimedOut => break,
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn a_leftover_reply_tail_is_read_away() {
        let left = Cell::new(2usize); // the IC-7300's stray FB FD
        let reads = Cell::new(0);
        drain(2, |buf| {
            reads.set(reads.get() + 1);
            let n = left.get().min(buf.len());
            left.set(left.get() - n);
            Ok((n, left.get() as u32))
        })
        .unwrap();
        assert_eq!(left.get(), 0);
        assert_eq!(reads.get(), 1);
    }

    #[test]
    fn a_line_that_keeps_talking_is_not_drained_forever() {
        let reads = Cell::new(0);
        drain(64, |buf| {
            reads.set(reads.get() + 1);
            Ok((buf.len(), 64))
        })
        .unwrap();
        assert_eq!(reads.get(), DRAIN_READS);
    }

    #[test]
    fn a_timeout_while_draining_is_not_an_error() {
        assert!(drain(5, |_| Err(io::Error::new(io::ErrorKind::TimedOut, "t"))).is_ok());
    }

    #[test]
    fn nothing_waiting_reads_nothing() {
        let reads = Cell::new(0);
        drain(0, |_| {
            reads.set(reads.get() + 1);
            Ok((0, 0))
        })
        .unwrap();
        assert_eq!(reads.get(), 0);
    }
}
