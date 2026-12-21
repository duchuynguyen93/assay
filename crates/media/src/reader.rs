//! One opened audio file, whatever the container or codec.
use std::fs::File;
use std::io::Read;
use std::path::Path;
use std::sync::atomic::AtomicBool;

use assay_core::{AudioInfo, Segment};

use crate::error::Result;
use crate::{ape, sym, wv};

/// Decoding backend behind [`Reader`].
pub(crate) trait Source: Send {
    /// Frames `start..start+len` (fewer at the end of the data); `Segment.start` is the true frame.
    fn read_segment(&mut self, start: u64, len: usize) -> Result<Segment>;
    /// Decode the whole file from the start, one block at a time; stops early when cancelled.
    fn for_each_block(&mut self, cancel: &AtomicBool, f: &mut dyn FnMut(&[Vec<f32>]))
    -> Result<()>;
}

/// An opened file: facts from the container plus decoding on demand.
pub struct Reader {
    info: AudioInfo,
    src: Box<dyn Source>,
}

impl Reader {
    /// Open by content (magic bytes), never by extension alone.
    pub fn open(path: &Path) -> Result<Self> {
        let mut magic = [0u8; 4];
        let n = File::open(path)?.read(&mut magic)?;
        let (info, src): (AudioInfo, Box<dyn Source>) = match &magic[..n] {
            b"MAC " => {
                let (i, s) = ape::open(path)?;
                (i, Box::new(s))
            }
            b"wvpk" => {
                let (i, s) = wv::open(path)?;
                (i, Box::new(s))
            }
            _ => {
                let (i, s) = sym::open(path)?;
                (i, Box::new(s))
            }
        };
        Ok(Self { info, src })
    }

    pub fn info(&self) -> &AudioInfo {
        &self.info
    }

    /// Read `len` frames from `start_frame`. May return fewer at the end of the data.
    pub fn read_segment(&mut self, start_frame: u64, len: usize) -> Result<Segment> {
        self.src.read_segment(start_frame, len)
    }

    /// Decode the whole file in order. Stops quietly when `cancel` is raised.
    pub fn for_each_block(
        &mut self,
        cancel: &AtomicBool,
        mut f: impl FnMut(&[Vec<f32>]),
    ) -> Result<()> {
        self.src.for_each_block(cancel, &mut f)
    }
}
