# CCDF FileType

I'm going to define a custom filetype for this project since I will be making my own embroidery planning software. This is where I will put info about the rules and set-up of the filetype

The extension stands for Crafting Corner Draft File

## Interpretation rules

* All bytes are in little-endian. 
* All representations of 2 dimensional objects are in row-major order w/ $(0, 0)$ being the top left
* Layer 0 is at the bottom with subsequent layers placed on top
* Control struct components (for the overall file and layers) appear in the order provided in the file description
* Opacity is always a representation of a normalized mapping; 0 is transparent 255 is fully opaque
* Flags are listed from most significant bit to least.
* CRC32 is specificially CRC-32/ISO-HDLC


## Compression Codes 

| Code | Description | 
| -- | -- | 
| 0 | Uncompressed | 
| 1 | RFC 1950 zlib | 
| 2 | RFC 1951 raw DEFLATE |

## Design

### Color Format 
All colors are in RGBa (displays sRGB) with the alpha straight (not premultiplied).
Color is therefore 4 channels, 1 byte per channel for 4 bytes total per pixel. ($\theta$ = 4 bytes).

While the actual canvas will not associate colors with DMC codes, there will be controls allowing one to only use DMC colors if desired. The thread blocking workflow will determine DMC colors based on the raw RGB of this image. 

Pixels are always stored in this order (all 8uint ranging 0 to 255): 
1. $R$ - Red channel
2. $G$ - Green channel
3. $B$ - Blue channel
4. $\alpha$ - Opacity (alpha) channel

### Storage Format

There are five primary portions of ccdf. 
1. Control Bytes Header
2. Palette - Subset colors selected to be in this work
3. Thumbnail - A precomputed smaller image of the work for display
4. Layer Controls - Information about how to interpret compressed layers
5. Layer Data - Compressed layers that are in the ccdf

#### Control Bytes Header 
Control information for how to interpret the rest of this datatype. 

| Component | Shorthand | Description | DataType | Size | 
| -- | -- | -- |  -- | -- |
| Extension magic bytes | | Four bytes representing CCDF in ascii to determine that the file is indeed a (hopefully uncorrupted) CCDF File | 8-bit uint | 4 bytes |
| Version | | The version of CCDF we are dealing with; Starts at 0 | 8-bit uint | 1 byte | 
| Flags | | Assorted flags that apply to the file |  | 1 byte | 
| &emsp;*Reserve* | | Space for future flags; all set to 0 | bool | 8 bit | 
| Number of Layers | $\ell$ | The number of layers that are compressed and saved on the tail end of the stored file | 8-bit uint | 1 byte |
| Number of Palette Colors | $\rho$ | The number of palette colors stored in the file | 8-bit uint | 1 byte | 
| Thumbnail Width | $tw$ | The width of the thumbnail picture | 8-bit uint | 1 byte | 
| Thumbnail Height | $th$ | The height of the thumbnail picture | 8-bit uint | 1 byte | 
| Width | $w$ | The width of the canvas in pixels. Max 10,000 | 16-bit uint | 2 bytes | 
| Height | $h$ | The height of the canvas in pixels. Max 10,000 | 16-bit uint | 2 bytes | 
| Base Color | | The color of the base canvas painted under layer 0. | sRGB | $\theta$ bytes | 
| CRC32 Checksum  | | Checksum for the control portion of the file (everything except the compressed layers, this field set to zeros during checksum computation) | 32-bit uint | 4 bytes | 

Total size = (18 + $\theta$) bytes

#### Palette 
Subset of colors selected to be in this work

Total size = $\rho \times \theta$ bytes 

#### Thumbnail 
Preview of the image to use in smaller displays without having to decompress the storage. 

Total Size = $tw \times th \times \theta$ bytes

#### Layer Controls

Control information for how to interpret each of the layers. Array of all layers. The $i^{th}$ layer is denoted as $\ell_i$

| Component | Shorthand | Description | DataType | Size | 
| -- | -- | -- | -- |  -- | 
| Opacity | | The opacity of the correspoinding layer | 8-bit uint | 1 byte |
| Flags | | Assorted flags that apply to the layer | | 1 byte |
| &emsp;*Visibility* | | Whether the current layer is visible (T if visible; F otherwise) | bool | 1 bit |
| &emsp;*isLine* | | T if the current layer refers to an "outline" of the embroidery file; F otherwise | bool | 1 bit |
| &emsp;*Reserve* | | Space for future flags; all set to 0 | bool | 6 bit | 
| Compression | | The code for the compression method chosen to compress this layer (see compression codes above) | 8-bit uint | 1 byte | 
| CRC32 Checksum  | | Checksum for the compressed layers | 32-bit uint | 4 bytes | 
| Compressed Size | $c$ |  The compressed size of the image $0 \leq x \leq 2^{30}$ | 32-bit uint | 4 bytes |
| Uncompressed Size | | The uncompressed size of the image $0 \leq x \leq 2^{30}$. Should always be $\theta wh$, used to verify compression. | 32-bit uint | 4 bytes |
 

Total Size = $\ell \times 15$ bytes

#### Layer Data

Total Size = $\Sigma_{i=0}^{\ell-1} c_i$

## Byte Layout

Diagrams show bytes in file order, 4 bytes per row. Offsets are in decimal. `[n]` marks which bytes of a field are shown when it wraps across rows; `[0]` is the least significant byte.

The diagrams are generated from the `.dot` files in [charts](./charts) and saved in [charts/gen](./charts/gen). After editing them, re-render from the repo root with:

```sh
make regenerate-charts
```

## Palette Entry, Thumbnail Pixel and Uncompressed Layer Pixel (4 bytes)

![Color layout](./charts/gen/ccdf_color.svg)

## Whole File

![CCDF file layout](./charts/gen/ccdf_file.svg)

### Control Bytes Header (22 bytes)

All 8 flag bits are currently reserved and set to 0.

![Control bytes header layout](./charts/gen/ccdf_header.svg)


### Layer Control Entry (15 bytes, repeated for each layer)

Offsets are relative to the start of the entry. Entry $i$ starts at $22 + 4\rho + 4 \cdot tw \cdot th + 15i$. Entries are packed with no padding.

![Layer control entry layout](./charts/gen/ccdf_layer_control.svg)

Layer flags:

![Layer flags layout](./charts/gen/ccdf_layer_flags.svg)

### Layer Data

Layers are stored back to back with no padding, in the same order as their control entries. Layer $i$ starts at $22 + 4\rho + 4 \cdot tw \cdot th + 15\ell + \Sigma_{j=0}^{i-1} c_j$.
