# DraftingTable



This is an app that will be built with SwiftUI to be downloaded on my iPad. It will have the tools required to load my custom file type from the backend service, edit the file-specific palette, and save it back to the cloud. 

## Capabilities I want to have



## Should support

- Layering w/ opacity controls
  - Add a layer
  - Delete a layer
  - Merge layers
  - Change layer opacity
  - Reorder layers
  - Layers are always "normal" blend mode -> Covering the layer below with opacity weights
- File-specific palette
- Pens 
  - Pressure sensitive and not
  - Eraser
  - Size control
  - Color Selection from eyedropper
- Undo/Redo
- Selection
  - Lasso
  - Magic Wand
  - Translate selected
  - Cut/copy; paste onto new layer
- Recommend DMC color based on LAB color space (Preview what the difference would be)
- Image Upload/translation
- Grid overlay
- Export to PNG & SVG
    - Use potrace on "line" layers for SVG
- DMC-only palette
- File-specific palette