# Windows performance checks

## Idle folder views

The comparison used release binaries on the same x64 Windows machine. Both used the same isolated profile with six direct folder portals of 300 files each and one recursive smart fence, Solid material, animations off, and fences hidden. Sampling started after four seconds of warm-up and ran for about 20 seconds. Working set and private memory are the means of ten samples.

| Build | Elapsed | Process CPU | Working set | Private memory | Handles |
| --- | ---: | ---: | ---: | ---: | ---: |
| Before directory notifications | 20.15 s | 109.4 ms | 32.4 MiB | 10.5 MiB | 367 |
| With directory notifications | 20.11 s | 62.5 ms | 32.7 MiB | 10.5 MiB | 383 |

This short idle run shows the CPU cost with ordinary filesystem notifications and idle portalled folders. The higher handle count includes the watcher. GPU usage, HyperGlass on visible fences, and scrolling are outside this run.

## Work bounds

- Portal and smart-search refresh use debounced directory notifications. Slow verification covers missed notifications, unavailable watches, and age filters. Two workers scan with a bounded queue and initialize OLE only when needed for shortcut filters.
- The icon and thumbnail queue is bounded. The cache trims least-recently-used entries above its entry or decoded-image budget and invalidates matching paths when the directory changes. Decoded images trigger repaint without rebuilding the scene.
- Roll and scroll animations use the frame clock while in motion. Expansion offsets are calculated when a title strip is expanded enough to need room, and visible HyperGlass surfaces keep their existing Acrylic fallback.

For a visible performance pass, record CPU and GPU data with the same displays, scaling and wallpaper on both builds. Exercise a large grid, rapid scroll, and repeated expansion with Solid and HyperGlass separately. Repeat each sample after the icon cache has warmed.
