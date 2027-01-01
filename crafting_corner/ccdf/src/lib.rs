//! Reader for Crafting Corner Draft Files, version 0.
//!
//! The format is specified in `docs/ccdf_filetype.md`. Canvases can be 400 MB
//! per layer uncompressed, so [`Ccdf::rows`] composites one row at a time
//! instead of inflating whole layers.

mod rows;

pub use rows::Rows;

use std::fmt;

pub const HEADER_LEN: usize = 22;
pub const LAYER_CONTROL_LEN: usize = 15;
pub const MAX_DIMENSION: u16 = 10_000;
pub const MAX_LAYER_BYTES: u32 = 1 << 30;

const MAGIC: &[u8; 4] = b"CCDF";
const CHECKSUM_OFFSET: usize = 18;

/// Straight-alpha sRGB, in file order: red, green, blue, alpha.
pub type Rgba = [u8; 4];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    BadMagic,
    UnsupportedVersion(u8),
    /// The input ends before `needed` bytes.
    Truncated {
        needed: usize,
    },
    TooLarge {
        width: u16,
        height: u16,
    },
    ControlChecksum,
    LayerChecksum {
        layer: usize,
    },
    UnknownCompression {
        layer: usize,
        code: u8,
    },
    /// A declared or actual layer size disagrees with the canvas or the limits.
    LayerSize {
        layer: usize,
    },
    Decompress {
        layer: usize,
    },
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::BadMagic => write!(f, "not a CCDF file"),
            Self::UnsupportedVersion(v) => write!(f, "unsupported CCDF version {v}"),
            Self::Truncated { needed } => write!(f, "file is truncated; expected {needed} bytes"),
            Self::TooLarge { width, height } => {
                write!(
                    f,
                    "canvas {width}x{height} exceeds {MAX_DIMENSION}x{MAX_DIMENSION}"
                )
            }
            Self::ControlChecksum => write!(f, "control data checksum mismatch"),
            Self::LayerChecksum { layer } => write!(f, "layer {layer} checksum mismatch"),
            Self::UnknownCompression { layer, code } => {
                write!(f, "layer {layer} uses unknown compression code {code}")
            }
            Self::LayerSize { layer } => write!(f, "layer {layer} has an invalid size"),
            Self::Decompress { layer } => write!(f, "layer {layer} could not be decompressed"),
        }
    }
}

impl std::error::Error for Error {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Header {
    pub layer_count: u8,
    pub palette_count: u8,
    pub thumbnail_width: u8,
    pub thumbnail_height: u8,
    pub width: u16,
    pub height: u16,
    pub base_color: Rgba,
    checksum: u32,
}

impl Header {
    /// Parses the first [`HEADER_LEN`] bytes. The checksum is not verified
    /// here because it also covers the rest of the control data.
    pub fn parse(bytes: &[u8]) -> Result<Self, Error> {
        let b = prefix(bytes, HEADER_LEN)?;
        if &b[..4] != MAGIC {
            return Err(Error::BadMagic);
        }
        if b[4] != 0 {
            return Err(Error::UnsupportedVersion(b[4]));
        }
        let width = u16::from_le_bytes([b[10], b[11]]);
        let height = u16::from_le_bytes([b[12], b[13]]);
        if width > MAX_DIMENSION || height > MAX_DIMENSION {
            return Err(Error::TooLarge { width, height });
        }
        Ok(Self {
            layer_count: b[6],
            palette_count: b[7],
            thumbnail_width: b[8],
            thumbnail_height: b[9],
            width,
            height,
            base_color: [b[14], b[15], b[16], b[17]],
            checksum: u32_at(b, CHECKSUM_OFFSET),
        })
    }

    fn thumbnail_offset(&self) -> usize {
        HEADER_LEN + usize::from(self.palette_count) * 4
    }

    fn layer_controls_offset(&self) -> usize {
        self.thumbnail_offset()
            + usize::from(self.thumbnail_width) * usize::from(self.thumbnail_height) * 4
    }

    /// Bytes before the layer data: all that [`Control::parse`] needs, so a
    /// preview can be fetched with a range request.
    pub fn control_len(&self) -> usize {
        self.layer_controls_offset() + usize::from(self.layer_count) * LAYER_CONTROL_LEN
    }

    fn layer_len(&self) -> u32 {
        u32::from(self.width) * u32::from(self.height) * 4
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Compression {
    None,
    Zlib,
    Deflate,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LayerControl {
    pub opacity: u8,
    pub visible: bool,
    pub is_line: bool,
    pub compression: Compression,
    pub compressed_len: u32,
    checksum: u32,
}

/// Everything before the layer data.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Control<'a> {
    pub header: Header,
    pub palette: Vec<Rgba>,
    /// RGBA pixels, `thumbnail_width * thumbnail_height * 4` bytes.
    pub thumbnail: &'a [u8],
    pub layers: Vec<LayerControl>,
}

impl<'a> Control<'a> {
    pub fn parse(bytes: &'a [u8]) -> Result<Self, Error> {
        let header = Header::parse(bytes)?;
        let b = prefix(bytes, header.control_len())?;

        let mut crc = crc32fast::Hasher::new();
        crc.update(&b[..CHECKSUM_OFFSET]);
        crc.update(&[0; 4]);
        crc.update(&b[HEADER_LEN..]);
        if crc.finalize() != header.checksum {
            return Err(Error::ControlChecksum);
        }

        let (thumb, controls) = (header.thumbnail_offset(), header.layer_controls_offset());
        let palette = b[HEADER_LEN..thumb].as_chunks::<4>().0.to_vec();
        let layers = b[controls..]
            .as_chunks::<LAYER_CONTROL_LEN>()
            .0
            .iter()
            .enumerate()
            .map(|(layer, c)| parse_layer(layer, c, header.layer_len()))
            .collect::<Result<_, _>>()?;

        Ok(Self {
            palette,
            thumbnail: &b[thumb..controls],
            layers,
            header,
        })
    }
}

fn parse_layer(layer: usize, c: &[u8], expected_len: u32) -> Result<LayerControl, Error> {
    let compression = match c[2] {
        0 => Compression::None,
        1 => Compression::Zlib,
        2 => Compression::Deflate,
        code => return Err(Error::UnknownCompression { layer, code }),
    };
    let compressed_len = u32_at(c, 7);
    if compressed_len > MAX_LAYER_BYTES
        || u32_at(c, 11) != expected_len
        || (compression == Compression::None && compressed_len != expected_len)
    {
        return Err(Error::LayerSize { layer });
    }
    Ok(LayerControl {
        opacity: c[0],
        // Flags are listed from the most significant bit down.
        visible: c[1] & 0x80 != 0,
        is_line: c[1] & 0x40 != 0,
        compression,
        compressed_len,
        checksum: u32_at(c, 3),
    })
}

/// A complete file with verified checksums. Layer data stays compressed.
#[derive(Debug, Clone)]
pub struct Ccdf<'a> {
    pub control: Control<'a>,
    layer_data: Vec<&'a [u8]>,
}

impl<'a> Ccdf<'a> {
    pub fn parse(bytes: &'a [u8]) -> Result<Self, Error> {
        let control = Control::parse(bytes)?;
        let mut start = control.header.control_len();
        let mut layer_data = Vec::with_capacity(control.layers.len());
        for (layer, info) in control.layers.iter().enumerate() {
            // Saturating: usize is 32 bits on wasm32, so hostile sizes could wrap.
            let end = start.saturating_add(info.compressed_len as usize);
            let data = bytes
                .get(start..end)
                .ok_or(Error::Truncated { needed: end })?;
            if crc32fast::hash(data) != info.checksum {
                return Err(Error::LayerChecksum { layer });
            }
            layer_data.push(data);
            start = end;
        }
        Ok(Self {
            control,
            layer_data,
        })
    }

    /// Composites the visible layers over the base color, top row first.
    pub fn rows(&self) -> Rows<'a> {
        Rows::new(&self.control, &self.layer_data)
    }
}

fn prefix(bytes: &[u8], len: usize) -> Result<&[u8], Error> {
    bytes.get(..len).ok_or(Error::Truncated { needed: len })
}

fn u32_at(b: &[u8], i: usize) -> u32 {
    u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]])
}
