# CCDF FileType

I'm going to define a custom filetype for this project since I will be making my own drawing software. This is where I will put info about the rules and set-up of the filetype

The extension stands for CraftCornerDrawingFile

## Should support

- Layering w/ opacity controls
    - Add a layer
    - Delete a layer
    - Merge layers
    - Change layer opacity
- Drawing-specific palette
- Pens 
    - Presssure sensitive and not
    - Eraser
    - Size control
    - Color Selection from eyedropper
- Selection
    - Lasso
    - Magic Pen
    - Translate selected
    - Cut/copy; paste onto new layer


Separate into 
* Control Bytes struct
    * Width (w) (pixels, 16-bit uint) (2 bytes)
    * Height (h) (pixels, 16-bit uint) (2 bytes)
    * Number of layers (8-bit uint) (1 byte)
    * Number of colors in palette (p) (8-bit uint) (1 byte)
    * FileType Version (8-bit uint) (1 byte)
    * Base Color (RGBa) (8-bit per channel) (4-byte)
    * Created (32-bit Unix Timestamp) (4 bytes)
    * Updated (32-bit Unix Timestamp) (4 bytes)
* Palette
    * p * 4 bytes
* Calculated display pixels
    * w * h * 4 bytes
* Layers
    * Control Struct 
        * opacity (8-bit uint) (1 byte)
    * w * h * 4 bytes + w * h * layer_control_struct_size