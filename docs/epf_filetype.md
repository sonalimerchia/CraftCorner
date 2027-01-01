# EPF FileType

I'm going to define a custom filetype for this project since I will be making my own embroidery planning software. This is where I will put info about the rules and set-up of the filetype

The extension stands for EmbroideryPlanningFile

## Should support

- Layering w/ opacity controls
  - Add a layer
  - Delete a layer
  - Merge layers
  - Change layer opacity
  - Layers are always "normal" blend mode -> Covering the layer below with opacity weights

- File-specific palette
- Pens 
  - Pressure sensitive and not
  - Eraser
  - Size control
  - Color Selection from eyedropper
- Selection
  - Lasso
  - Magic Wand
  - Translate selected
  - Cut/copy; paste onto new layer



## Design

All bytes are in little-endian. 

### Color Format 
All colors are in RGBa (displays sRGB) with the alpha premultiplied (with the alpha channel, not the layer opacity).
Color is therefore 4 channels, 1 byte per channel for 4 bytes total per pixel. ($\theta$ = 4 bytes)

### Storage Format

There are four primary portions of epf. 
1. Control Bytes Header
2. Palette - Subset of DMC colors selected to be in this work
3. Thumbnail - A precomputed smaller image of the work for display
4. Layer Controls - Information about how to interpret compressed layers
4. Layer Data - Compressed layers that are in the epf

#### Control Bytes Header 
Control information for how to interpret the rest of this datatype. 

| Component | Shorthand | Description | DataType | Size | 
| -- | -- | -- |  -- | -- |
| Version | | The version of EPF we are dealing with; Starts at 0 | 8-bit uint | 1 byte | 
| Flags | | Assorted flags that apply to the file |  | 1 byte | 
| &emsp;*DMC Only* | | Only allow DMC colors (T/F) | bool | 1 bit |
| &emsp;*Reserve* | | Space for future flags | bool | 7 bit | 
| Number of Layers | $\ell$ | The number of layers that are compressed and saved on the tail end of the stored file | 8-bit uint | 1 byte |
| Number of Palette Colors | $\rho$ | The number of palette colors stored in the file | 8-bit uint | 1 byte | 
| Thumbnail Width | $tw$ | The width of the thumbnail picture | 8-bit uint | 1 byte | 
| Thumbnail Height | $th$ | The height of the thumbnail picture | 8-bit uint | 1 byte | 
| Width | $w$ | The width of the canvas in pixels | 16-bit uint | 2 bytes | 
| Height | $h$ | The height of the canvas in pixels | 16-bit uint | 2 bytes | 
| Base Color | | The color of the base canvas painted under layer 0. | sRGB | $\theta$ bytes | 

Total size = (11 + $\theta$) bytes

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
| &emsp;*Reserve* | | Space for future flags | bool | 6 bit | 
| Compression | | The code for the compression method chosen to compress this layer (uncompressed, zlib, LZ4, etc) | 8-bit uint | 1 byte | 
| CRC 32 Checksum  | | Checksum for the compressed layers | 32-bit hex | 4 bytes | 
| Compressed Size | $c$ |  The compressed size of the image $0 \leq x \leq 2^{34}$ | 64-bit uint | 8 bytes |
| Uncompressed Size | | The uncompressed size of the image $0 \leq x \leq 2^{34}$ | 64-bit uint | 8 bytes |

Total Size = $\ell \times 23$ bytes

#### Layer Data

Total Size = $\Sigma_{i=0}^\ell c_i$
