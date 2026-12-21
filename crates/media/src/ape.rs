//! Monkey's Audio (.ape) via `ape-decoder` (MIT/Apache-2.0). Frames are independent, so seeking
//! decodes only the frames that overlap the request.
use std::fs::File;
use std::io::BufReader;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use ape_decoder::{ApeDecoder, ApeError};
use assay_core::{AudioInfo, Segment};

use crate::MediaError;
use crate::error::Result;
use crate::reader::Source;

pub(crate) struct ApeSource {
    dec: ApeDecoder<BufReader<File>>,
    channels: usize,
    bits: u16,
    unsigned8: bool,
    total: u64,
    per_frame: u64,
    frame_count: u32,
}

fn map_err(e: ApeError) -> MediaError {
    match e {
        ApeError::Io(e) => MediaError::Io(e.to_string()),
        ApeError::UnsupportedVersion(_) => MediaError::Unsupported,
        other => MediaError::Damaged(other.to_string()),
    }
}

pub(crate) fn open(path: &Path) -> Result<(AudioInfo, ApeSource)> {
    let dec = ApeDecoder::new(BufReader::new(File::open(path)?)).map_err(map_err)?;
    let i = dec.info().clone();
    if i.is_floating_point || !matches!(i.bits_per_sample, 8 | 16 | 24 | 32) || i.channels == 0 {
        return Err(MediaError::Unsupported);
    }
    let info = AudioInfo {
        codec: "Monkey's Audio".into(),
        lossless: true,
        sample_rate: i.sample_rate,
        channels: i.channels,
        bits: Some(u32::from(i.bits_per_sample)),
        frames: Some(i.total_samples),
    };
    let src = ApeSource {
        channels: usize::from(i.channels),
        bits: i.bits_per_sample,
        unsigned8: !i.is_signed_8bit,
        total: i.total_samples,
        per_frame: u64::from(i.blocks_per_frame).max(1),
        frame_count: i.total_frames,
        dec,
    };
    Ok((info, src))
}

impl ApeSource {
    /// Decode one APE frame into planar f32.
    fn frame(&mut self, idx: u32) -> Result<Vec<Vec<f32>>> {
        let bytes = self.dec.decode_frame(idx).map_err(map_err)?;
        Ok(deinterleave(
            &bytes,
            self.channels,
            self.bits,
            self.unsigned8,
        ))
    }
}

/// Little-endian interleaved PCM bytes to planar f32, scaled by a power of two.
fn deinterleave(bytes: &[u8], channels: usize, bits: u16, unsigned8: bool) -> Vec<Vec<f32>> {
    let width = usize::from(bits / 8);
    let frames = bytes.len() / (width * channels);
    let mut out = vec![Vec::with_capacity(frames); channels];
    for frame in bytes.chunks_exact(width * channels) {
        for (ch, s) in out.iter_mut().zip(frame.chunks_exact(width)) {
            let v = match bits {
                8 if unsigned8 => (f32::from(s[0]) - 128.0) / 128.0,
                8 => f32::from(s[0] as i8) / 128.0,
                16 => f32::from(i16::from_le_bytes([s[0], s[1]])) / 32768.0,
                24 => (i32::from_le_bytes([0, s[0], s[1], s[2]]) >> 8) as f32 / 8_388_608.0,
                _ => {
                    (f64::from(i32::from_le_bytes([s[0], s[1], s[2], s[3]])) / 2_147_483_648.0)
                        as f32
                }
            };
            ch.push(v);
        }
    }
    out
}

impl Source for ApeSource {
    fn read_segment(&mut self, start: u64, len: usize) -> Result<Segment> {
        let end = start.saturating_add(len as u64).min(self.total);
        let mut seg = Segment {
            start,
            channels: Vec::new(),
        };
        if start >= end {
            return Ok(seg);
        }
        let first = (start / self.per_frame) as u32;
        let last = ((end - 1) / self.per_frame) as u32;
        let mut err = None;
        for idx in first..=last.min(self.frame_count.saturating_sub(1)) {
            let planar = match self.frame(idx) {
                Ok(p) => p,
                Err(e) => {
                    err = Some(e);
                    break;
                }
            };
            let f0 = u64::from(idx) * self.per_frame;
            let n = planar.first().map_or(0, Vec::len) as u64;
            let from = start.max(f0) - f0;
            let to = end.min(f0 + n).saturating_sub(f0);
            if seg.channels.is_empty() {
                seg.channels = vec![Vec::new(); planar.len()];
                seg.start = f0 + from;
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
        for idx in 0..self.frame_count {
            if cancel.load(Ordering::Relaxed) {
                return Ok(());
            }
            match self.frame(idx) {
                Ok(p) => {
                    any = true;
                    f(&p);
                }
                Err(e) if !any => return Err(e),
                Err(_) => break,
            }
        }
        Ok(())
    }
}
