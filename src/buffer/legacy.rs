//! Variable-width pages for legacy text. Keep only a pair of offsets and
//! a cumulative newline count per page. Pages begin on character boundaries
//! in both encodings; the original file stays the backing store.
use super::{Buffer, Node, PAGE, Source, disk::Disk};
use encoding_rs::{DecoderResult, Encoding};
use memchr::{memchr, memchr_iter};
use std::{
    fs::File,
    io::{self, BufReader, Read, Seek, SeekFrom, Write},
    ops::Range,
};

#[derive(Clone, Copy)]
struct Point {
    disk: usize,
    utf8: usize,
}
pub(super) struct Map {
    codec: &'static Encoding,
    // Includes a sentinel at EOF, so page i spans points i and i+1.
    points: Vec<Point>,
}
fn invalid() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "文档编码无效，无法无损读取。")
}

impl Map {
    pub(super) fn start(&self, page: usize) -> usize {
        self.points[page].utf8
    }
    pub(super) fn locate(&self, pos: usize) -> usize {
        self.points.partition_point(|p| p.utf8 <= pos) - 1
    }
    pub(super) fn page(&self, disk: &Disk, i: usize) -> io::Result<Vec<u8>> {
        let from = self.points[i];
        let to = self.points[i + 1];
        let mut raw = vec![0; to.disk - from.disk];
        disk.read(from.disk, &mut raw)?;
        let mut data = vec![0; to.utf8 - from.utf8 + 4];
        let mut decoder = self.codec.new_decoder_without_bom_handling();
        let (status, read, written) =
            decoder.decode_to_utf8_without_replacement(&raw, &mut data, true);
        if !matches!(status, DecoderResult::InputEmpty)
            || read != raw.len()
            || written != to.utf8 - from.utf8
        {
            return Err(invalid());
        }
        data.truncate(written);
        Ok(data)
    }
}

impl Buffer {
    pub(crate) fn from_encoded_file(
        mut file: File,
        skip: u64,
        len: usize,
        codec: &'static Encoding,
        mut update: impl FnMut(usize, &str) -> io::Result<()>,
    ) -> io::Result<Self> {
        file.seek(SeekFrom::Start(skip))?;
        let mut reader = BufReader::with_capacity(512 * 1024, file);
        // A single GB18030 byte can produce three bytes (U+20AC).
        let chunk = if codec == encoding_rs::GB18030 {
            PAGE / 3 - 8
        } else {
            PAGE / 2
        };
        let mut raw = vec![0; chunk];
        let mut utf8 = vec![0; PAGE];
        let mut carry = 0;
        let mut at = Point { disk: 0, utf8: 0 };
        let mut points = vec![at];
        let mut prefix = vec![0usize];
        while at.disk < len {
            let size = raw.len().min(len - at.disk);
            reader.read_exact(&mut raw[carry..size])?;
            let mut decoder = codec.new_decoder_without_bom_handling();
            let (status, read, written) =
                decoder.decode_to_utf8_without_replacement(&raw[..size], &mut utf8, true);
            let consumed = match status {
                DecoderResult::InputEmpty => read,
                DecoderResult::Malformed(size_bad, after) if at.disk + size < len => read
                    .checked_sub(usize::from(size_bad) + usize::from(after))
                    .ok_or_else(invalid)?,
                _ => return Err(invalid()),
            };
            carry = size - consumed;
            if consumed == 0 || carry > 3 || written == 0 || memchr(0, &utf8[..written]).is_some() {
                return Err(invalid());
            }
            at.disk += consumed;
            at.utf8 = at.utf8.checked_add(written).ok_or_else(invalid)?;
            let line = std::str::from_utf8(&utf8[..written]).map_err(|_| invalid())?;
            update(at.disk, line)?;
            points.push(at);
            prefix.push(prefix.last().unwrap() + memchr_iter(b'\n', line.as_bytes()).count());
            raw.copy_within(consumed..size, 0);
        }
        let disk = Disk::new(reader.into_inner(), skip, Some(Map { codec, points }));
        let source = Source::from_disk(disk, at.utf8, prefix);
        Ok(Self {
            root: Node::leaf(source.clone(), 0, at.utf8),
            disk: Some(source),
        })
    }

    /// Copy untouched, complete pages as bytes. Transcode only inserted
    /// text and the edges of edited pages. Memory stays bounded even for
    /// a multi-gigabyte save during a background search.
    pub(crate) fn write_legacy(
        &self,
        codec: &'static Encoding,
        w: &mut dyn Write,
    ) -> io::Result<()> {
        let mut pending = Vec::<u8>::with_capacity(PAGE + 4);
        let mut raw = Vec::new();
        let mut encoded = Vec::new();
        let mut transcode = |src: &Source, range: Range<usize>, writer: &mut dyn Write| {
            src.visit(range, &mut |b| {
                if b.contains(&0) {
                    return Err(invalid());
                }
                pending.extend_from_slice(b);
                let upto = match std::str::from_utf8(&pending) {
                    Ok(_) => pending.len(),
                    Err(e) if e.error_len().is_none() => e.valid_up_to(),
                    _ => return Err(invalid()),
                };
                let s = std::str::from_utf8(&pending[..upto]).map_err(|_| invalid())?;
                if codec == encoding_rs::GB18030 {
                    let (bytes, _, err) = codec.encode(s);
                    if err {
                        return Err(invalid());
                    }
                    writer.write_all(&bytes)?;
                } else {
                    encoded.clear();
                    let le = codec == encoding_rs::UTF_16LE;
                    for ch in s.encode_utf16() {
                        let pair = if le {
                            ch.to_le_bytes()
                        } else {
                            ch.to_be_bytes()
                        };
                        encoded.extend_from_slice(&pair);
                    }
                    writer.write_all(&encoded)?;
                }
                pending.copy_within(upto.., 0);
                pending.truncate(pending.len() - upto);
                Ok(())
            })?;
            if !pending.is_empty() {
                return Err(invalid());
            }
            Ok(())
        };
        if let Some(root) = &self.root {
            root.leaves(&mut |source, r| {
                if let Some(disk) = source.as_disk()
                    && let Some(map) = &disk.legacy
                    && codec == map.codec
                {
                    let from = map.points.partition_point(|p| p.utf8 < r.start);
                    let to = map.locate(r.end);
                    if from < to {
                        transcode(source, r.start..map.start(from), w)?;
                        let mut cursor = map.points[from].disk;
                        let end = map.points[to].disk;
                        while cursor < end {
                            let n = (end - cursor).min(512 * 1024);
                            raw.resize(n, 0);
                            disk.read(cursor, &mut raw)?;
                            w.write_all(&raw)?;
                            cursor += n;
                        }
                        return transcode(source, map.start(to)..r.end, w);
                    }
                }
                transcode(source, r, w)
            })?;
        }
        if !self.writable() {
            return Err(invalid());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_that_no_longer_decodes_invalidates_every_snapshot() -> io::Result<()> {
        let mut file = tempfile::tempfile()?;
        file.write_all(b"A\0B\0")?;
        let buffer =
            Buffer::from_encoded_file(file.try_clone()?, 0, 4, encoding_rs::UTF_16LE, |_, _| {
                Ok(())
            })?;
        let snapshot = buffer.clone();
        assert!(buffer.writable());

        // Replace the first code unit with an unpaired high surrogate
        // between the initial scan and the first uncached page read.
        file.rewind()?;
        file.write_all(&0xd800u16.to_le_bytes())?;
        assert!(snapshot.try_bytes(0..2).is_err());
        assert!(buffer.failed());
        assert!(!buffer.writable());
        Ok(())
    }
}
