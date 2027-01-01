# CCDF FileType

I'm going to define a custom filetype for this project since I will be making my own embroidery planning software. This is where I will put info about the rules and set-up of the filetype

The extension stands for Crafting Corner Draft File

## Interpretation rules

* All bytes are in little-endian. 
* All representations of 2 dimensional objects are in row-major order
* Layer 0 is at the bottom with subsequent layers placed on top
* Control struct components (for the overall file and layers) appear in the order provided in the file description

## Compression Codes 

| Code | Description | 
| -- | -- | 
| 0 | Uncompressed | 
| 1 | zlib | 
| 2 | LZ4 |

## Design

### Color Format 
All colors are in RGBa (displays sRGB) with the alpha straight (not premultiplied).
Color is therefore 4 channels, 1 byte per channel for 4 bytes total per pixel. ($\theta$ = 4 bytes)

Pixels are always stored in this order (all 8uint ranging 0 to 255): 
1. $R$ - Red channel
2. $G$ - Green channel
3. $B$ - Blue channel
4. $\alpha$ - representing a normalized mapping; 0 is transparent 255 is fully opaque

### Storage Format

There are five primary portions of ccdf. 
1. Control Bytes Header
2. Palette - Subset of DMC colors selected to be in this work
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
| &emsp;*DMC Only* | | Only allow DMC colors (T/F) | bool | 1 bit |
| &emsp;*Reserve* | | Space for future flags; all set to 0 | bool | 7 bit | 
| Number of Layers | $\ell$ | The number of layers that are compressed and saved on the tail end of the stored file | 8-bit uint | 1 byte |
| Number of Palette Colors | $\rho$ | The number of palette colors stored in the file | 8-bit uint | 1 byte | 
| Thumbnail Width | $tw$ | The width of the thumbnail picture | 8-bit uint | 1 byte | 
| Thumbnail Height | $th$ | The height of the thumbnail picture | 8-bit uint | 1 byte | 
| Width | $w$ | The width of the canvas in pixels | 16-bit uint | 2 bytes | 
| Height | $h$ | The height of the canvas in pixels | 16-bit uint | 2 bytes | 
| Base Color | | The color of the base canvas painted under layer 0. | sRGB | $\theta$ bytes | 
| CRC32 Checksum  | | Checksum for the entire file | 32-bit uint | 4 bytes | 

Total size = (18 + $\theta$) bytes

#### Palette 
Subset of DMC colors selected to be in this work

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
| Compression | | The code for the compression method chosen to compress this layer (uncompressed, zlib, LZ4, etc) | 8-bit uint | 1 byte | 
| CRC32 Checksum  | | Checksum for the compressed layers | 32-bit uint | 4 bytes | 
| Compressed Size | $c$ |  The compressed size of the image $0 \leq x \leq 2^{34}$ | 64-bit uint | 8 bytes |
| Uncompressed Size | | The uncompressed size of the image $0 \leq x \leq 2^{34}$. Should always be $\theta wh$, used to verify compression. | 64-bit uint | 8 bytes |

Total Size = $\ell \times 23$ bytes

#### Layer Data

Total Size = $\Sigma_{i=0}^{\ell-1} c_i$
