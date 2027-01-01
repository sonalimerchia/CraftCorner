use std::io::Write;

use ccdf::{Ccdf, Control, Error, Header};
use flate2::{
    Compression,
    write::{DeflateEncoder, ZlibEncoder},
};

const WHITE: [u8; 4] = [255; 4];
const RED: [u8; 4] = [255, 0, 0, 255];
const BLUE: [u8; 4] = [0, 0, 255, 255];
const CLEAR: [u8; 4] = [0; 4];

struct Layer {
    opacity: u8,
    flags: u8,
    code: u8,
    pixels: Vec<u8>,
}

fn layer(opacity: u8, flags: u8, code: u8, pixels: &[[u8; 4]]) -> Layer {
    Layer {
        opacity,
        flags,
        code,
        pixels: pixels.concat(),
    }
}

/// Builds a file with a one-color palette and a 1x1 thumbnail.
fn build(width: u16, height: u16, layers: &[Layer]) -> Vec<u8> {
    let mut f = b"CCDF".to_vec();
    f.extend([0, 0, layers.len() as u8, 1, 1, 1]);
    f.extend(width.to_le_bytes());
    f.extend(height.to_le_bytes());
    f.extend(WHITE);
    f.extend([0; 4]);
    f.extend(RED);
    f.extend(BLUE);
    let mut data = Vec::new();
    for l in layers {
        let packed = match l.code {
            1 => {
                let mut e = ZlibEncoder::new(Vec::new(), Compression::default());
                e.write_all(&l.pixels).unwrap();
                e.finish().unwrap()
            }
            2 => {
                let mut e = DeflateEncoder::new(Vec::new(), Compression::default());
                e.write_all(&l.pixels).unwrap();
                e.finish().unwrap()
            }
            _ => l.pixels.clone(),
        };
        f.extend([l.opacity, l.flags, l.code]);
        f.extend(crc32fast::hash(&packed).to_le_bytes());
        f.extend((packed.len() as u32).to_le_bytes());
        f.extend((u32::from(width) * u32::from(height) * 4).to_le_bytes());
        data.extend(packed);
    }
    let crc = crc32fast::hash(&f);
    f[18..22].copy_from_slice(&crc.to_le_bytes());
    f.extend(data);
    f
}

fn render(bytes: &[u8]) -> Result<Vec<u8>, Error> {
    let file = Ccdf::parse(bytes)?;
    let mut rows = file.rows();
    let mut out = Vec::new();
    while let Some(row) = rows.next_row()? {
        out.extend_from_slice(row);
    }
    Ok(out)
}

#[test]
fn control_parses_without_layer_data() {
    let bytes = build(1, 1, &[layer(255, 0xC0, 0, &[RED])]);
    let header = Header::parse(&bytes[..ccdf::HEADER_LEN]).unwrap();
    assert_eq!(header.control_len(), 22 + 4 + 4 + 15);
    let control = Control::parse(&bytes[..header.control_len()]).unwrap();
    assert_eq!(control.palette, [RED]);
    assert_eq!(control.thumbnail, BLUE);
    assert!(control.layers[0].visible && control.layers[0].is_line);
}

#[test]
fn composites_in_order_for_every_compression() {
    for code in 0..=2 {
        let bytes = build(
            1,
            3,
            &[
                layer(255, 0x80, code, &[RED, RED, CLEAR]),
                layer(255, 0x80, code, &[BLUE, CLEAR, CLEAR]),
                layer(255, 0x00, code, &[RED, BLUE, BLUE]), // hidden
            ],
        );
        assert_eq!(
            render(&bytes).unwrap(),
            [BLUE, RED, WHITE].concat(),
            "code {code}"
        );
    }
}

#[test]
fn applies_layer_opacity() {
    let bytes = build(1, 1, &[layer(51, 0x80, 0, &[RED])]); // 20%
    assert_eq!(render(&bytes).unwrap(), [255, 204, 204, 255]);
}

#[test]
fn rejects_corruption() {
    let good = build(1, 1, &[layer(255, 0x80, 0, &[RED])]);
    let flip = |i: usize| {
        let mut b = good.clone();
        b[i] ^= 1;
        render(&b).unwrap_err()
    };
    assert_eq!(flip(0), Error::BadMagic);
    assert_eq!(flip(4), Error::UnsupportedVersion(1));
    assert_eq!(flip(22), Error::ControlChecksum);
    assert_eq!(flip(good.len() - 1), Error::LayerChecksum { layer: 0 });
    for len in 0..good.len() {
        assert!(
            matches!(render(&good[..len]), Err(Error::Truncated { .. })),
            "length {len}"
        );
    }
}

#[test]
fn rejects_layers_that_inflate_to_the_wrong_size() {
    let short = build(1, 2, &[layer(255, 0x80, 1, &[RED])]);
    assert_eq!(render(&short), Err(Error::Decompress { layer: 0 }));
    let long = build(1, 1, &[layer(255, 0x80, 1, &[RED, RED])]);
    assert_eq!(render(&long), Err(Error::LayerSize { layer: 0 }));
}
