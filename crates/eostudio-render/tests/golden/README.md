# Renderer golden images

Only **synthetic** goldens may be committed here. They are rendered by tests
from test-authored bitmaps (`assert_golden` in `eostudio_render::testing`), such
as `raster_synthetic.png`.

Goldens rendered from real Endless Online data must never be committed, because
game data is never committed. Those are local, human-reviewed baselines under
the gitignored workspace `target/goldens/` directory, compared with
`assert_local_golden`. On mismatch the helper writes `<name>.actual.png` next
to the baseline; run with `EOSTUDIO_BLESS=1` to update a baseline.
