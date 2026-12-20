use super::super::{Source, Transfer, stage};
use super::*;
use sha2::{Digest, Sha256};
use std::{
    io::Cursor,
    sync::{Arc, atomic::AtomicUsize},
};

#[test]
fn small_fast_and_short_lived_transfers_stay_on_one_connection() {
    let slow = Duration::from_secs(2);
    assert!(!worthwhile(80_000, Duration::from_secs(1), 80 * MIB));
    assert!(!worthwhile(80_000, slow, 9 * MIB));
    assert!(!worthwhile(12 * MIB, slow, 100 * MIB));
    assert!(!worthwhile(3 * MIB, slow, 12 * MIB));
    assert!(worthwhile(80_000, slow, 80 * MIB));
    assert!(worthwhile(MIB, slow, 16 * MIB));
}

const SIZE: u64 = 16 * MIB;
fn fixture() -> (Arc<[u8]>, Installer) {
    let bytes: Arc<[u8]> = (0..SIZE).map(|i| (i % 251) as u8).collect();
    let installer = Installer {
        name: "Rabbit-fixture.pkg".into(),
        size: SIZE,
        digest: Sha256::digest(&bytes).into(),
        source: Source::GitHub,
        url: String::new(),
    };
    (bytes, installer)
}

fn part(data: &Arc<[u8]>, span: Range<u64>) -> Transfer {
    let mut cursor = Cursor::new(data.clone());
    cursor.set_position(span.start);
    Transfer {
        reader: Box::new(cursor.take(span.end - span.start)),
        range: Some(span),
    }
}

// Model a slow beginning followed by a fast stream. The interval is measured
// between reads, never from request creation or a redirect.
struct SlowStart {
    calls: usize,
    reader: Box<dyn Read>,
}
impl Read for SlowStart {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        self.calls += 1;
        if self.calls == 2 {
            std::thread::sleep(Duration::from_millis(1550));
        }
        self.reader.read(buf)
    }
}
fn slow(data: &Arc<[u8]>) -> Transfer {
    let mut response = part(data, 0..SIZE);
    response.reader = Box::new(SlowStart {
        calls: 0,
        reader: response.reader,
    });
    response
}

#[test]
fn interrupted_parts_resume_at_the_first_missing_byte_and_verify_in_file_order() {
    let (bytes, installer) = fixture();
    let dir = tempfile::tempdir().unwrap();
    let progress = Progress::default();
    let spans = Mutex::new(vec![]);
    let ready = stage(dir.path(), installer, &progress, |_, range| {
        if range.start == 0 {
            return Ok(slow(&bytes));
        }
        spans.lock().unwrap().push(range.clone());
        let mut response = part(&bytes, range.clone());
        if range.end == SIZE && range.end - range.start == 2 * MIB {
            response.reader = Box::new(response.reader.take(333));
        }
        Ok(response)
    })
    .unwrap();
    let spans = spans.into_inner().unwrap();
    assert!(spans.contains(&(SIZE - 2 * MIB..SIZE)));
    assert!(spans.contains(&(SIZE - 2 * MIB + 333..SIZE)));
    assert_eq!(progress.received.load(Ordering::Acquire), SIZE);
    assert_eq!(std::fs::read(&ready.path).unwrap(), bytes.as_ref());
}

#[test]
fn broken_original_connection_can_rejoin_without_refetching_the_prefix() {
    let (data, installer) = fixture();
    let progress = Progress::default();
    let offset = 12345;
    let mut file = tempfile::tempfile().unwrap();
    file.write_all(&data[..offset as usize]).unwrap();
    progress.received.store(offset, Ordering::Release);
    let resumed = AtomicBool::new(false);
    let open = |_: &Installer, span: Range<u64>| {
        assert!(span.start >= offset);
        if span.start == offset + 777 {
            resumed.store(true, Ordering::Release);
        }
        Ok(part(&data, span))
    };
    let mut reader = Cursor::new(&data[offset as usize..]).take(777);
    assert!(finish(&mut file, &installer, &progress, &open, &mut reader, offset).unwrap());
    assert!(resumed.load(Ordering::Acquire));
    assert_eq!(progress.received.load(Ordering::Acquire), SIZE);
    file.rewind().unwrap();
    super::super::transfer::verify(file, &installer, &progress).unwrap();
}

#[test]
fn ignored_ranges_use_a_single_response_without_a_second_download() {
    let (bytes, installer) = fixture();
    let dir = tempfile::tempdir().unwrap();
    let calls = AtomicUsize::new(0);
    let result = stage(dir.path(), installer, &Progress::default(), |_, span| {
        assert_eq!(calls.fetch_add(1, Ordering::AcqRel), 0);
        assert_eq!(span, 0..SIZE);
        let mut whole = slow(&bytes);
        whole.range = None;
        Ok(whole)
    });
    assert!(result.is_ok());
}

#[test]
fn losing_range_support_discards_scattered_bytes_and_finishes_serially() {
    let (bytes, installer) = fixture();
    let dir = tempfile::tempdir().unwrap();
    let returned_whole = AtomicBool::new(false);
    let resumed = AtomicBool::new(false);
    let result = stage(dir.path(), installer, &Progress::default(), |_, span| {
        if span.start == 0 {
            return Ok(slow(&bytes));
        }
        if span.end - span.start <= 2 * MIB {
            returned_whole.store(true, Ordering::Release);
            return Ok(Transfer {
                range: None,
                reader: Box::new(std::io::repeat(0)),
            });
        }
        resumed.store(true, Ordering::Release);
        Ok(part(&bytes, span))
    });
    assert!(returned_whole.load(Ordering::Acquire));
    assert!(resumed.load(Ordering::Acquire));
    assert_eq!(std::fs::read(result.unwrap().path).unwrap(), bytes.as_ref());
}

#[test]
fn corrupt_parallel_bytes_do_not_reach_the_cache() {
    let (bytes, installer) = fixture();
    let dir = tempfile::tempdir().unwrap();
    let result = stage(dir.path(), installer, &Progress::default(), |_, span| {
        if span.start == 0 {
            return Ok(slow(&bytes));
        }
        let mut response = part(&bytes, span.clone());
        response.reader = Box::new(std::io::repeat(0).take(span.end - span.start));
        Ok(response)
    });
    assert!(result.err().unwrap().to_string().contains("SHA-256"));
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
}

#[test]
fn cancelling_a_parallel_download_stops_all_writers() {
    let (bytes, installer) = fixture();
    let dir = tempfile::tempdir().unwrap();
    let progress = Progress::default();
    let result = stage(dir.path(), installer, &progress, |_, span| {
        if span.start == 0 {
            return Ok(slow(&bytes));
        }
        progress.cancel.store(true, Ordering::Release);
        Ok(part(&bytes, span))
    });
    assert!(result.is_err());
    assert!(progress.received.load(Ordering::Acquire) < SIZE);
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
}
