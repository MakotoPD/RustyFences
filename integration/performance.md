# Windows performance checks

## Idle folder views

The comparison used release binaries on the same x64 Windows machine. Both used the same isolated profile with six direct folder portals of 300 files each and one recursive smart fence, Solid material, animations off, and fences hidden. Sampling started after four seconds of warm-up and ran for about 20 seconds. Working set and private memory are the means of ten samples.

| Build | Elapsed | Process CPU | Working set | Private memory | Handles |
| --- | ---: | ---: | ---: | ---: | ---: |
| Before directory notifications | 20.15 s | 109.4 ms | 32.4 MiB | 10.5 MiB | 367 |
| With directory notifications | 20.11 s | 62.5 ms | 32.7 MiB | 10.5 MiB | 383 |

This short idle run shows the CPU cost with ordinary filesystem notifications and idle portalled folders. The higher handle count includes the watcher. GPU usage, HyperGlass on visible fences, and scrolling are outside this run.

A separate idle run used the same profile with the fences shown and Solid material. It compared the original release binary with the build containing the bounded icon cache. Over 20 seconds the baseline used 468.8 ms of CPU and 35.0 MiB of working set. The candidate used 46.9 ms and 32.7 MiB. Both used 10.3 MiB of private memory. These local runs illustrate the cost of the old polling loop and are sensitive to window activity and filesystem cache state.

## Work bounds

- Portal and smart-search refresh use debounced directory notifications. Slow verification covers missed notifications, unavailable watches, and age filters. Two workers scan with a bounded queue and initialize OLE only when needed for shortcut filters.
- The icon and thumbnail queue is bounded. The cache trims least-recently-used entries above its entry or decoded-image budget and invalidates matching paths when the directory changes. Decoded images trigger repaint without rebuilding the scene.
- Roll and scroll animations use the frame clock while in motion. Expansion offsets are calculated when a title strip is expanded enough to need room, and visible HyperGlass surfaces keep their existing Acrylic fallback.

For a visible performance pass, record CPU and GPU data with the same displays, scaling and wallpaper on both builds. Exercise a large grid, rapid scroll, and repeated expansion with Solid and HyperGlass separately. Repeat each sample after the icon cache has warmed.
