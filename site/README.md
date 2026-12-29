# EO Studio website

`site/` is the static page published at the project website. It is plain HTML, CSS and
JavaScript with no build step: `index.html` is the page, `site.js` swaps still pictures for
recordings and switches the theme sample, and `media/` holds every picture and recording
the page uses.

## The four commands

Run these from the repository root:

```sh
cargo xtask site capture            # record every picture and video into site/media/
cargo xtask site check              # check links, media, picture sizes and unused files
cargo xtask site build              # check, then copy the page into target/site/
cargo xtask site publish            # build, then write target/site as one gh-pages commit
```

`site capture` accepts scene names after the command (`cargo xtask site capture map-paint
gui-try`) and `--list` to print every known scene. Capturing everything clears old media
first, so `site/media/` only contains files the page references.

Capturing needs the Endless Online test data and `ffmpeg` on `PATH`:

- Test data: run `cargo xtask testdata`, or set `EOSTUDIO_TESTDATA` to a folder containing
  `server/` and `client/`. The capture test stops with a message if it is missing. Game
  data is never committed to the repository or copied into `site/`.
- `ffmpeg` must have the VP9 (`libvpx-vp9`) and H.264 (`libx264`) encoders. Recordings
  are written as VP9 profile 1 (4:4:4) WebM and H.264 (4:2:0, faststart) MP4, plus a PNG
  still for each recording and every other scene.

`cargo xtask site check` fails when a local link is broken, a file is missing or unused,
an `<img>` width/height does not match its PNG, a `<link rel="icon">` sizes does not match
its PNG, or a recording is missing one of its three files (PNG, WebM, MP4).
`cargo xtask site build` copies only the files the page uses into
`target/site/`, plus `.nojekyll`. `cargo xtask site publish` commits that folder on a local
`gh-pages` branch and prints the push command; it never pushes by itself.

GitHub Pages only needs to be enabled once by the repository owner: in the repository's
Settings → Pages, choose the `gh-pages` branch and the `/` (root) folder as the source.
After that, `cargo xtask site publish` followed by `git push origin gh-pages` updates the
site.

## Captures live in one test

Every picture and recording is made by the ignored `site::site_capture` test in
`crates/eostudio/src/tests/site.rs`, driving the real application through the headless
harness. Scenes use widget handles, accessible names, entities, tiles and document
coordinates from the open project; do not use fixed screen pixels, because they break
when a panel or font changes. Recordings act out short interactions with the app's own
virtual clock so two runs produce identical frames.

To add a scene (for example a new recording called `my-scene`):

1. Add `"my-scene"` to `SCENES` and, for a recording, to `RECORDINGS` in
   `crates/eostudio/src/tests/site.rs`.
2. Add a `capture_my_scene(out: &Path)` function and call it from `capture_scene`.
   Stills end with `Director::finish_still`; recordings use `Director` actions
   (`move_to`, `click`, `drag_path`, `pan_drag`, `wait`, `hold_end`) and end with
   `finish_recording`. Keep recordings between 6 and 14 seconds.
3. Reference it from `site/index.html` as an `<img src="media/my-scene.png">` with the
   real PNG `width` and `height`, and for a recording wrap it in
   `<figure data-video="my-scene">`. Write clear alt text and a caption.
4. Run `cargo xtask site capture my-scene`, review the output, then `cargo xtask site check`.

The test `site_scene_names_match_index_html` fails if `SCENES` and the media referenced
by `index.html`/`style.css` drift apart, and `site_frames_are_deterministic` replays a
short scene twice to keep the captures deterministic.

## Files

- `index.html`, `style.css`, `site.js`: the page. The page still works with JavaScript
  off by showing the PNG stills and one theme picture; captions get Play/Pause buttons.
- `media/`: generated captures, icons, banner, stills, theme pictures and icons. Only
  files referenced by the page belong here.
- `fonts/`: web fonts generated from bevel's pixel UI font. `site/tools/webfont.py` is the
  untouched conversion helper that made them; it is not run during capture or build and
  is kept as-is for reference/reproducing the TTFs.
