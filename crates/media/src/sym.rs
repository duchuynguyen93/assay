//! Symphonia backend: FLAC, ALAC, PCM (WAV/AIFF/CAF), MP3, AAC, Vorbis, ADPCM.
//! Structure after aurum's decoder.rs (duchuynguyen93/aurum, MIT, same author).
use std::fs::File;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use assay_core::{AudioInfo, Segment};
use symphonia::core::audio::{Audio, GenericAudioBufferRef};
use symphonia::core::codecs::audio::well_known::*;
use symphonia::core::codecs::audio::{AudioCodecId, AudioDecoder, AudioDecoderOptions};
use symphonia::core::errors::Error as SymError;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, FormatReader, SeekMode, SeekTo, TrackType};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::units::{Duration, TimeBase, Timestamp};

use crate::MediaError;
use crate::error::Result;
use crate::reader::Source;

/// Display name and exactness of a codec. Decided by codec id, never by file extension.
fn describe(id: AudioCodecId) -> (&'static str, bool) {
    match id {
        CODEC_ID_FLAC => ("FLAC", true),
        CODEC_ID_ALAC => ("ALAC", true),
        CODEC_ID_WAVPACK => ("WavPack", true),
        CODEC_ID_MONKEYS_AUDIO => ("Monkey's Audio", true),
        CODEC_ID_TTA => ("TTA", true),
        CODEC_ID_MP3 => ("MP3", false),
        CODEC_ID_MP2 => ("MP2", false),
        CODEC_ID_MP1 => ("MP1", false),
        CODEC_ID_AAC => ("AAC", false),
        CODEC_ID_VORBIS => ("Vorbis", false),
        CODEC_ID_OPUS => ("Opus", false),
        CODEC_ID_PCM_ALAW | CODEC_ID_PCM_MULAW => ("G.711", false),
        CODEC_ID_ADPCM_G722
        | CODEC_ID_ADPCM_G726
        | CODEC_ID_ADPCM_G726LE
        | CODEC_ID_ADPCM_MS
        | CODEC_ID_ADPCM_IMA_WAV
        | CODEC_ID_ADPCM_IMA_QT => ("ADPCM", false),
        id if is_pcm(id) => ("PCM", true),
        _ => ("Unknown", false),
    }
}

fn is_pcm(id: AudioCodecId) -> bool {
    let pcm = [
        CODEC_ID_PCM_S32LE,
        CODEC_ID_PCM_S32BE,
        CODEC_ID_PCM_S24LE,
        CODEC_ID_PCM_S24BE,
        CODEC_ID_PCM_S16LE,
        CODEC_ID_PCM_S16BE,
        CODEC_ID_PCM_S8,
        CODEC_ID_PCM_U32LE,
        CODEC_ID_PCM_U32BE,
        CODEC_ID_PCM_U24LE,
        CODEC_ID_PCM_U24BE,
        CODEC_ID_PCM_U16LE,
        CODEC_ID_PCM_U16BE,
        CODEC_ID_PCM_U8,
        CODEC_ID_PCM_F32LE,
        CODEC_ID_PCM_F32BE,
        CODEC_ID_PCM_F64LE,
        CODEC_ID_PCM_F64BE,
    ];
    pcm.contains(&id)
}

/// Bit depth from the ALAC magic cookie (symphonia does not copy it into the codec parameters).
fn alac_bit_depth(mut cookie: &[u8]) -> Option<u32> {
    // The cookie may sit behind "frma" and "alac" atoms of 12 bytes each.
    for tag in [b"frma", b"alac"] {
        if cookie.get(4..8) == Some(tag) {
            cookie = cookie.get(12..)?;
        }
    }
    cookie.get(5).map(|b| u32::from(*b))
}

fn map_err(e: SymError) -> MediaError {
    match e {
        SymError::IoError(e) if e.kind() == ErrorKind::UnexpectedEof => {
            MediaError::Damaged("file ends too early".into())
        }
        SymError::IoError(e) => MediaError::Io(e.to_string()),
        SymError::Unsupported(_) => MediaError::Unsupported,
        other => MediaError::Damaged(other.to_string()),
    }
}

/// Demuxer plus decoder for one pass over the file.
struct Stream {
    format: Box<dyn FormatReader>,
    decoder: Box<dyn AudioDecoder>,
}

/// Track facts that stay the same across reopen.
struct Meta {
    track_id: u32,
    time_base: TimeBase,
    start_ts: i64,
    rate: u32,
    /// Leading encoder-delay frames. Decoding with gapless off keeps them, but packet
    /// timestamps do not count them, so they are added back.
    delay: i128,
}

pub(crate) struct SymSource {
    path: PathBuf,
    stream: Stream,
    meta: Meta,
    frames: Option<u64>,
    planar: Vec<Vec<f32>>,
    /// The demuxer has hit the end; some containers cannot seek after that, so reopen first.
    spent: bool,
}

enum Step {
    /// A block was decoded into `planar`; payload is its absolute first frame.
    Block(u64),
    /// A packet was unusable and skipped.
    Skip,
    End,
}

fn open_stream(path: &Path) -> Result<(Stream, Meta, AudioInfo)> {
    let file = File::open(path)?;
    let mss = MediaSourceStream::new(Box::new(file), Default::default());
    let mut hint = Hint::new();
    if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
        hint.with_extension(ext);
    }
    let format = symphonia::default::get_probe()
        .probe(
            &hint,
            mss,
            FormatOptions::default(),
            MetadataOptions::default(),
        )
        .map_err(map_err)?;
    let track = format
        .default_track(TrackType::Audio)
        .ok_or(MediaError::Unsupported)?;
    let params = track
        .codec_params
        .as_ref()
        .and_then(|p| p.audio())
        .ok_or(MediaError::Unsupported)?;
    let rate = params
        .sample_rate
        .filter(|r| *r > 0)
        .ok_or(MediaError::Unsupported)?;
    let channels = params
        .channels
        .as_ref()
        .map(|c| c.count())
        .ok_or(MediaError::Unsupported)?;
    let (codec, lossless) = describe(params.codec);
    // Gapless trimming shifts positions differently for seek and full decode; keep raw frames.
    let options = AudioDecoderOptions::default().gapless(false);
    let decoder = symphonia::default::get_codecs()
        .make_audio_decoder(params, &options)
        .map_err(map_err)?;
    let time_base = track
        .time_base
        .or_else(|| TimeBase::try_from_recip(rate))
        .ok_or(MediaError::Unsupported)?;
    let frames = track.num_frames.or_else(|| {
        let dur = i128::from(track.duration?.get());
        let tb = i128::from(time_base.numer.get()) * i128::from(rate);
        u64::try_from(dur * tb / i128::from(time_base.denom.get())).ok()
    });
    let info = AudioInfo {
        codec: codec.to_string(),
        lossless,
        sample_rate: rate,
        channels: u16::try_from(channels).unwrap_or(u16::MAX),
        bits: params
            .bits_per_sample
            .or(params.bits_per_coded_sample)
            .or_else(|| match (params.codec, params.extra_data.as_deref()) {
                (CODEC_ID_ALAC, Some(cookie)) => alac_bit_depth(cookie),
                _ => None,
            })
            .filter(|b| *b > 0),
        frames,
    };
    let meta = Meta {
        track_id: track.id,
        time_base,
        start_ts: track.start_ts.get(),
        rate,
        delay: i128::from(track.delay.unwrap_or(0)),
    };
    Ok((Stream { format, decoder }, meta, info))
}

pub(crate) fn open(path: &Path) -> Result<(AudioInfo, SymSource)> {
    let (stream, meta, info) = open_stream(path)?;
    let src = SymSource {
        path: path.to_path_buf(),
        stream,
        meta,
        frames: info.frames,
        planar: Vec::new(),
        spent: false,
    };
    Ok((info, src))
}

impl Meta {
    /// Timestamp in time-base ticks to absolute frame index (never negative).
    fn to_frames(&self, ts: Timestamp, trim_start: Duration) -> u64 {
        let ticks = i128::from(ts.get()) - i128::from(self.start_ts) - i128::from(trim_start.get());
        let num = i128::from(self.time_base.numer.get()) * i128::from(self.rate);
        let den = i128::from(self.time_base.denom.get());
        u64::try_from((ticks * num + den / 2) / den + self.delay).unwrap_or(0)
    }

    fn to_ticks(&self, frame: u64) -> Timestamp {
        let num = i128::from(self.time_base.numer.get()) * i128::from(self.rate);
        let den = i128::from(self.time_base.denom.get());
        let raw = i128::from(frame).saturating_sub(self.delay).max(0);
        let ticks = i128::from(self.start_ts) + raw * den / num;
        Timestamp::new(i64::try_from(ticks).unwrap_or(i64::MAX))
    }
}

impl SymSource {
    fn reopen(&mut self) -> Result<()> {
        self.stream = open_stream(&self.path)?.0;
        self.spent = false;
        Ok(())
    }

    /// Decode the next packet of our track into `planar`.
    fn step(&mut self) -> Result<Step> {
        let packet = match self.stream.format.next_packet() {
            Ok(Some(p)) => p,
            Ok(None) => {
                self.spent = true;
                return Ok(Step::End);
            }
            // Truncated or garbled tail: what came before is still good.
            Err(SymError::IoError(e)) if e.kind() != ErrorKind::UnexpectedEof => {
                return Err(MediaError::Io(e.to_string()));
            }
            Err(_) => {
                self.spent = true;
                return Ok(Step::End);
            }
        };
        if packet.track_id != self.meta.track_id {
            return Ok(Step::Skip);
        }
        let (ts, trim) = (packet.pts, packet.trim_start);
        match self.stream.decoder.decode(&packet) {
            Ok(buf) => {
                to_planar(buf, &mut self.planar);
                Ok(Step::Block(self.meta.to_frames(ts, trim)))
            }
            Err(SymError::DecodeError(_) | SymError::IoError(_)) => Ok(Step::Skip),
            Err(e) => Err(map_err(e)),
        }
    }

    fn seek(&mut self, frame: u64) -> bool {
        let to = SeekTo::Timestamp {
            ts: self.meta.to_ticks(frame),
            track_id: self.meta.track_id,
        };
        if self.stream.format.seek(SeekMode::Accurate, to).is_ok() {
            self.stream.decoder.reset();
            true
        } else {
            false
        }
    }
}

impl Source for SymSource {
    fn read_segment(&mut self, start: u64, len: usize) -> Result<Segment> {
        let empty = |start| Segment {
            start,
            channels: Vec::new(),
        };
        if len == 0 || self.frames.is_some_and(|n| start >= n) {
            return Ok(empty(start));
        }
        // Seeking may be unsupported or fail; then decode from the top. Either way the position
        // comes from the packet timestamp actually reached.
        if self.spent {
            self.reopen()?;
        }
        if !self.seek(start) {
            self.reopen()?;
        }
        let mut out: Vec<Vec<f32>> = Vec::new();
        let mut seg_start = start;
        let mut started = false;
        loop {
            match self.step()? {
                Step::End => break,
                Step::Skip if started => break,
                Step::Skip => {}
                Step::Block(pos) => {
                    let n = self.planar.first().map_or(0, Vec::len);
                    let skip = if started {
                        0
                    } else if pos + n as u64 <= start {
                        continue;
                    } else {
                        start.saturating_sub(pos) as usize
                    };
                    if !started {
                        started = true;
                        seg_start = pos.max(start);
                        out = vec![Vec::new(); self.planar.len()];
                    }
                    for (dst, src) in out.iter_mut().zip(&self.planar) {
                        dst.extend_from_slice(&src[skip.min(src.len())..]);
                    }
                    if out.first().map_or(0, Vec::len) >= len {
                        out.iter_mut().for_each(|c| c.truncate(len));
                        break;
                    }
                }
            }
        }
        if !started {
            return Err(MediaError::Damaged(format!(
                "no audio could be decoded at frame {start}"
            )));
        }
        Ok(Segment {
            start: seg_start,
            channels: out,
        })
    }

    fn for_each_block(
        &mut self,
        cancel: &AtomicBool,
        f: &mut dyn FnMut(&[Vec<f32>]),
    ) -> Result<()> {
        self.reopen()?;
        let mut any = false;
        while !cancel.load(Ordering::Relaxed) {
            match self.step()? {
                Step::End => break,
                Step::Skip => {}
                Step::Block(_) => {
                    any = true;
                    f(&self.planar);
                }
            }
        }
        if any || cancel.load(Ordering::Relaxed) {
            Ok(())
        } else {
            Err(MediaError::Damaged("no audio could be decoded".into()))
        }
    }
}

/// Convert a decoded buffer to planar f32. Integer input is scaled by a power of two, so 16 and
/// 24-bit samples stay exact; 32-bit goes through f64.
fn to_planar(buf: GenericAudioBufferRef<'_>, out: &mut Vec<Vec<f32>>) {
    macro_rules! planes {
        ($b:expr, |$s:ident| $conv:expr) => {{
            let n = $b.num_planes();
            out.resize_with(n, Vec::new);
            for (i, dst) in out.iter_mut().enumerate() {
                dst.clear();
                if let Some(p) = $b.plane(i) {
                    dst.extend(p.iter().map(|&$s| $conv));
                }
            }
        }};
    }
    match buf {
        GenericAudioBufferRef::U8(b) => planes!(b, |s| f32::from(i16::from(s) - 128) / 128.0),
        GenericAudioBufferRef::U16(b) => planes!(b, |s| (i32::from(s) - 32768) as f32 / 32768.0),
        GenericAudioBufferRef::U24(b) => {
            planes!(b, |s| (i64::from(s.inner()) - 8_388_608) as f32
                / 8_388_608.0)
        }
        GenericAudioBufferRef::U32(b) => {
            planes!(
                b,
                |s| ((i64::from(s) - 2_147_483_648) as f64 / 2_147_483_648.0) as f32
            )
        }
        GenericAudioBufferRef::S8(b) => planes!(b, |s| f32::from(s) / 128.0),
        GenericAudioBufferRef::S16(b) => planes!(b, |s| f32::from(s) / 32768.0),
        GenericAudioBufferRef::S24(b) => planes!(b, |s| s.inner() as f32 / 8_388_608.0),
        GenericAudioBufferRef::S32(b) => planes!(b, |s| (f64::from(s) / 2_147_483_648.0) as f32),
        GenericAudioBufferRef::F32(b) => planes!(b, |s| s),
        GenericAudioBufferRef::F64(b) => planes!(b, |s| s as f32),
    }
}
