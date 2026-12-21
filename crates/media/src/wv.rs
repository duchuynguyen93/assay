//! WavPack (.wv) via `wavicle` (MPL-2.0, unmodified dependency). Blocks decode independently, so a
//! segment decodes only the blocks that overlap it. Mono and stereo, lossless only.
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use assay_core::{AudioInfo, Segment};
use wavicle::block::{BlockHeader, HEADER_LEN};
use wavicle::{DecodedStream, Error as WvError, decode_stream};

use crate::MediaError;
use crate::error::Result;
use crate::reader::Source;

/// One audio block in the file.
struct Blk {
    offset: u64,
    len: usize,
    /// First frame, relative to the first block.
    first: u64,
    frames: u32,
}

pub(crate) struct WvSource {
    file: File,
    blocks: Vec<Blk>,
    channels: usize,
    bits: u32,
}

fn map_err(e: WvError) -> MediaError {
    match e {
        WvError::OutOfScope(_) | WvError::NotYetImplemented(_) | WvError::UnsupportedVersion(_) => {
            MediaError::Unsupported
        }
        other => MediaError::Damaged(other.to_string()),
    }
}

pub(crate) fn open(path: &Path) -> Result<(AudioInfo, WvSource)> {
    let mut file = File::open(path)?;
    let file_len = file.metadata()?.len();
    let mut blocks: Vec<Blk> = Vec::new();
    let mut declared = None;
    let (mut offset, mut base, mut next) = (0u64, None, 0u64);
    let mut head = [0u8; HEADER_LEN];
    while offset + HEADER_LEN as u64 <= file_len {
        file.seek(SeekFrom::Start(offset))?;
        file.read_exact(&mut head)?;
        // A tag or garbage after the last block ends the stream.
        let Ok(h) = BlockHeader::parse(&head) else {
            break;
        };
        let len = h.block_len();
        if offset + len as u64 > file_len {
            break; // truncated block
        }
        if h.flags.is_hybrid() || h.flags.is_dsd() || h.flags.is_float() {
            return Err(MediaError::Unsupported);
        }
        if h.block_samples > 0 {
            let b = *base.get_or_insert(h.block_index);
            declared = declared.or(h.total_samples);
            // Same index twice means more than two channels spread over several blocks.
            if h.block_index.wrapping_sub(b) != next {
                return Err(MediaError::Unsupported);
            }
            blocks.push(Blk {
                offset,
                len,
                first: next,
                frames: h.block_samples,
            });
            next += u64::from(h.block_samples);
        }
        offset += len as u64;
    }
    let first = blocks
        .first()
        .ok_or_else(|| MediaError::Damaged("no WavPack audio block".into()))?;
    let mut src = WvSource {
        file,
        channels: 0,
        bits: 0,
        blocks: Vec::new(),
    };
    let probe = read_block(&mut src.file, first)?;
    src.channels = probe.channels as usize;
    src.bits = probe.bits_per_sample;
    src.blocks = blocks;
    let info = AudioInfo {
        codec: "WavPack".into(),
        lossless: true,
        sample_rate: probe.sample_rate,
        channels: probe.channels as u16,
        bits: Some(probe.bits_per_sample),
        frames: Some(declared.unwrap_or(next)),
    };
    Ok((info, src))
}

fn read_block(file: &mut File, b: &Blk) -> Result<DecodedStream> {
    let mut buf = vec![0u8; b.len];
    file.seek(SeekFrom::Start(b.offset))?;
    file.read_exact(&mut buf)?;
    decode_stream(&buf).map_err(map_err)
}

impl WvSource {
    fn planar(&self, s: &DecodedStream) -> Vec<Vec<f32>> {
        let ch = self.channels.max(1);
        let scale = 2f64.powi(self.bits as i32 - 1);
        let mut out = vec![Vec::with_capacity(s.samples.len() / ch); ch];
        for frame in s.samples.chunks_exact(ch) {
            for (dst, &v) in out.iter_mut().zip(frame) {
                dst.push((f64::from(v) / scale) as f32);
            }
        }
        out
    }
}

impl Source for WvSource {
    fn read_segment(&mut self, start: u64, len: usize) -> Result<Segment> {
        let end = start.saturating_add(len as u64);
        let mut seg = Segment {
            start,
            channels: Vec::new(),
        };
        let mut err = None;
        let idx = self
            .blocks
            .partition_point(|b| b.first + u64::from(b.frames) <= start);
        for i in idx..self.blocks.len() {
            let b = &self.blocks[i];
            if b.first >= end {
                break;
            }
            let planar = match read_block(&mut self.file, b) {
                Ok(s) => self.planar(&s),
                Err(e) => {
                    err = Some(e);
                    break;
                }
            };
            let n = planar.first().map_or(0, Vec::len) as u64;
            let from = start.max(b.first) - b.first;
            let to = end.min(b.first + n) - b.first;
            if seg.channels.is_empty() {
                seg.channels = vec![Vec::new(); planar.len()];
                seg.start = b.first + from;
            }
            for (dst, src) in seg.channels.iter_mut().zip(&planar) {
                dst.extend_from_slice(&src[from.min(to) as usize..to as usize]);
            }
        }
        match err {
            Some(e) if seg.channels.is_empty() => Err(e),
            _ => Ok(seg),
        }
    }

    fn for_each_block(
        &mut self,
        cancel: &AtomicBool,
        f: &mut dyn FnMut(&[Vec<f32>]),
    ) -> Result<()> {
        let mut any = false;
        for i in 0..self.blocks.len() {
            if cancel.load(Ordering::Relaxed) {
                return Ok(());
            }
            match read_block(&mut self.file, &self.blocks[i]) {
                Ok(s) => {
                    any = true;
                    f(&self.planar(&s));
                }
                Err(e) if !any => return Err(e),
                Err(_) => break,
            }
        }
        Ok(())
    }
}
