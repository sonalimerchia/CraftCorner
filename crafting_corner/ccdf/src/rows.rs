use std::io::Read;

use flate2::bufread::{DeflateDecoder, ZlibDecoder};

use crate::{Compression, Control, Error, Rgba};

enum Source<'a> {
    Raw(&'a [u8]),
    Zlib(ZlibDecoder<&'a [u8]>),
    Deflate(DeflateDecoder<&'a [u8]>),
}

impl Read for Source<'_> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        match self {
            Self::Raw(r) => r.read(buf),
            Self::Zlib(r) => r.read(buf),
            Self::Deflate(r) => r.read(buf),
        }
    }
}

struct Layer<'a> {
    index: usize,
    opacity: u8,
    source: Source<'a>,
}

/// Streams composited RGBA rows. Created by [`crate::Ccdf::rows`].
pub struct Rows<'a> {
    layers: Vec<Layer<'a>>,
    base: Rgba,
    remaining: u16,
    out: Vec<u8>,
    scratch: Vec<u8>,
}

impl<'a> Rows<'a> {
    pub(crate) fn new(control: &Control<'a>, data: &[&'a [u8]]) -> Self {
        let layers = control
            .layers
            .iter()
            .zip(data)
            .enumerate()
            .filter(|(_, (info, _))| info.visible && info.opacity > 0)
            .map(|(index, (info, &data))| Layer {
                index,
                opacity: info.opacity,
                source: match info.compression {
                    Compression::None => Source::Raw(data),
                    Compression::Zlib => Source::Zlib(ZlibDecoder::new(data)),
                    Compression::Deflate => Source::Deflate(DeflateDecoder::new(data)),
                },
            })
            .collect();
        let row_len = usize::from(control.header.width) * 4;
        Self {
            layers,
            base: control.header.base_color,
            remaining: control.header.height,
            out: vec![0; row_len],
            scratch: vec![0; row_len],
        }
    }

    /// Returns the next row, or `None` after the last one. The buffer is
    /// reused, so copy it if you need to keep it. Stop after an error.
    pub fn next_row(&mut self) -> Result<Option<&[u8]>, Error> {
        if self.remaining == 0 {
            return Ok(None);
        }
        self.remaining -= 1;
        for px in self.out.as_chunks_mut::<4>().0.iter_mut() {
            px.copy_from_slice(&self.base);
        }
        for layer in &mut self.layers {
            let fail = |_| Error::Decompress { layer: layer.index };
            layer.source.read_exact(&mut self.scratch).map_err(fail)?;
            for (dst, src) in self
                .out
                .as_chunks_mut::<4>()
                .0
                .iter_mut()
                .zip(self.scratch.as_chunks::<4>().0.iter())
            {
                blend(dst, src, layer.opacity);
            }
            // Reading to the end also verifies zlib's trailing checksum.
            if self.remaining == 0 && layer.source.read(&mut [0]).map_err(fail)? != 0 {
                return Err(Error::LayerSize { layer: layer.index });
            }
        }
        Ok(Some(&self.out))
    }
}

/// "Normal" blend of straight-alpha `src` over `dst`.
fn blend(dst: &mut [u8], src: &[u8], opacity: u8) {
    // Alphas are scaled by 255 * 255 to keep the math exact in integers.
    const ONE: u64 = 255 * 255;
    let sa = u64::from(src[3]) * u64::from(opacity);
    if sa == 0 {
        return;
    }
    if sa == ONE {
        dst.copy_from_slice(src);
        return;
    }
    let da = u64::from(dst[3]) * (ONE - sa); // scaled by 255 * ONE
    let sa = sa * 255; // scaled by 255 * ONE
    let total = sa + da;
    for i in 0..3 {
        dst[i] = ((u64::from(src[i]) * sa + u64::from(dst[i]) * da + total / 2) / total) as u8;
    }
    dst[3] = ((total + ONE / 2) / ONE) as u8;
}
