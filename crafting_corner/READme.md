# CraftCorner

This is the primary project access & management app. It will be built in Rust as a PWA. Authentication will be via Google. 

## Desired Tabs

1. Projects - File view of all projects
   1. Crochet - filtered file view of just crochet projects
   2. Knitting - filtered file view of just knitting projects
   3. Embroidery - filtered file view of just embroidery projects
   4. Digital Art - filtered file view of just digital art projects
2. Archive - Old projects in a compressed (but openable zip file and finished product pictures)
3. ThreadTracker - Tracker to see which DMC threads I have in stock at home
4. Cart - All items added to the immediate shopping list (link to their associated projects)
5. Research - All links & notes
   1. Youtube - filtered list of youtube videos and notes
   2. Ravelry - filtered list of ravelry patterns and notes
   3. Assorted Links - filtered list of random links and notes



For Crafting Corner Draft Files I should be able to go through a "thread blocking" workflow where it 

1. identifies the DMC thread colors in a Crafting Corner Draft File
2. lets me approve them as distinct colors, merge, or disregard a color. 
3. creates a mapping from 1-# to the DMC color codes
4. generates a legend
5. generates labeled version of the design
6. shows me what colors I have and what I need to purchase (based on the thread tracker); allows me to add all missing colors to the shopping list for the project and "cart"

## Desired File Types

1. Stitch counter - Allow multiple labeled counters on a single screen for a project. Add indicator to show whether I'm counting at the end of a row or the beginning (includes in-progress row?). Allow setting a goal for the counter
2. Crafting Corner Draft File (.ccdf)
3. Notes - Rich text editor
4. Shopping List - (allows note for an item, store I'm planning to get it from, etc). click button to add to "cart" so I get it the next time I'm out
5. Image (png or jpeg)
6. Link (with optional attached note)

## Development

Built with [Leptos](https://leptos.dev) (client-side rendered) and [Trunk](https://trunkrs.dev).

```sh
cargo install trunk --locked  # once
trunk serve                   # dev server on http://localhost:8080
trunk build --release         # static site in dist/
cargo test -p ccdf            # file format tests
```

- `src/` - the app
- `ccdf/` - Crafting Corner Draft File reader with no UI dependencies. Spec is in [docs](../docs/ccdf_filetype.md)
- `scripts/` - generates the service worker, which precaches each release build. Dev builds don't cache

The host must serve `index.html` for unknown paths, and should send `Cache-Control: no-cache` for `index.html` and `sw.js`.
