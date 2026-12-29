use crate::layout::Bounds;
use serde::{Deserialize, Serialize};

/// Slot between tab centres, adapted from PecoFence (Apache-2.0),
/// crates/app/src/fence_window/tabs.rs, `merge_slot_for`.
pub fn tab_slot(x: f32, rects: &[(f32, f32)]) -> usize {
    for (i, (tx, tw)) in rects.iter().enumerate() {
        if x < tx + tw / 2.0 {
            return i;
        }
    }
    rects.len()
}

/// PecoFence's proportional tab widths, with start and spacing supplied by the
/// RustyFences strip. The rendering and drag hit test share these rectangles.
pub fn tab_rects(natural: &[f32], start: f32, gap: f32, available: f32) -> Vec<(f32, f32)> {
    let available = available.max(0.0);
    let gap_w = gap.min(available / natural.len().max(1) as f32 * 0.2);
    let gaps = gap_w * natural.len().saturating_sub(1) as f32;
    let total: f32 = natural.iter().sum::<f32>() + gaps;
    let factor = if total > available {
        ((available - gaps) / (total - gaps).max(0.001)).max(0.0)
    } else {
        1.0
    };
    let mut x = start;
    natural
        .iter()
        .map(|n| {
            let w = (n * factor).max(0.0);
            let r = (x, w);
            x += w + gap_w;
            r
        })
        .collect()
}

/// Align nearby edges or leave a fixed gap between neighbouring panels.
pub fn snap_neighbors(
    bounds: Bounds,
    neighbors: impl Iterator<Item = Bounds>,
    threshold: u32,
    gap: i32,
    resize: bool,
) -> Bounds {
    let mut x = None;
    let mut y = None;
    let consider = |best: &mut Option<i32>, delta: i32| {
        if delta.unsigned_abs() <= threshold
            && best.is_none_or(|old| delta.unsigned_abs() < old.unsigned_abs())
        {
            *best = Some(delta);
        }
    };
    for next in neighbors {
        let overlap_x = bounds.x < next.right() && bounds.right() > next.x;
        let overlap_y = bounds.y < next.bottom() && bounds.bottom() > next.y;
        if overlap_y {
            consider(&mut x, next.right().saturating_sub(bounds.right()));
            consider(
                &mut x,
                next.x.saturating_sub(gap).saturating_sub(bounds.right()),
            );
            if !resize {
                consider(&mut x, next.x.saturating_sub(bounds.x));
                consider(
                    &mut x,
                    next.right().saturating_add(gap).saturating_sub(bounds.x),
                );
            }
        }
        if overlap_x {
            consider(&mut y, next.bottom().saturating_sub(bounds.bottom()));
            consider(
                &mut y,
                next.y.saturating_sub(gap).saturating_sub(bounds.bottom()),
            );
            if !resize {
                consider(&mut y, next.y.saturating_sub(bounds.y));
                consider(
                    &mut y,
                    next.bottom().saturating_add(gap).saturating_sub(bounds.y),
                );
            }
        }
    }
    let (x, y) = (x.unwrap_or_default(), y.unwrap_or_default());
    if resize {
        Bounds {
            width: bounds.width.saturating_add_signed(x),
            height: bounds.height.saturating_add_signed(y),
            ..bounds
        }
    } else {
        Bounds {
            x: bounds.x.saturating_add(x),
            y: bounds.y.saturating_add(y),
            ..bounds
        }
    }
}

/// Find the closest available position for a rectangle, keeping its size and clearance.
/// A closest point lies on an obstacle boundary, a work-area edge, or the requested axis.
pub fn nearest_open(
    desired: Bounds,
    area: Bounds,
    neighbors: &[Bounds],
    gap: u32,
) -> Option<Bounds> {
    let desired = desired.fitted(area);
    let mut xs = vec![
        desired.x,
        area.x,
        area.right().saturating_sub_unsigned(desired.width),
    ];
    let mut ys = vec![
        desired.y,
        area.y,
        area.bottom().saturating_sub_unsigned(desired.height),
    ];
    for neighbor in neighbors {
        xs.push(
            neighbor
                .x
                .saturating_sub_unsigned(gap)
                .saturating_sub_unsigned(desired.width),
        );
        xs.push(neighbor.right().saturating_add_unsigned(gap));
        ys.push(
            neighbor
                .y
                .saturating_sub_unsigned(gap)
                .saturating_sub_unsigned(desired.height),
        );
        ys.push(neighbor.bottom().saturating_add_unsigned(gap));
    }
    let order = |values: &mut Vec<i32>, origin: i32, start: i32, end: i32| {
        values.retain(|coord| (start..=end).contains(coord));
        values.sort_unstable_by_key(|coord| (coord.abs_diff(origin), *coord));
        values.dedup();
    };
    order(
        &mut xs,
        desired.x,
        area.x,
        area.right().saturating_sub_unsigned(desired.width),
    );
    order(
        &mut ys,
        desired.y,
        area.y,
        area.bottom().saturating_sub_unsigned(desired.height),
    );
    let mut best = None;
    for x in xs {
        let dx = u64::from(x.abs_diff(desired.x)).pow(2);
        for &y in &ys {
            let distance = dx.saturating_add(u64::from(y.abs_diff(desired.y)).pow(2));
            if best.is_some_and(|(score, _)| distance >= score) {
                break;
            }
            let candidate = Bounds { x, y, ..desired };
            if neighbors
                .iter()
                .all(|other| !candidate.overlaps(*other, gap))
            {
                best = Some((distance, candidate));
            }
        }
    }
    best.map(|(_, bounds)| bounds)
}

#[derive(Clone, Copy)]
pub struct PushFence {
    pub bounds: Bounds,
    pub display: Bounds,
    pub expanding: bool,
    pub movable: bool,
    pub gap: u32,
}

/// Temporarily offset windows under an expanding fence. Each offset is computed from
/// the same baseline on every frame, including when a preview rolls back into place.
pub fn push_offsets(fences: &[PushFence]) -> Vec<u32> {
    let mut order: Vec<_> = (0..fences.len()).collect();
    order.sort_by_key(|&i| (fences[i].bounds.y, fences[i].bounds.x));
    let mut offsets = vec![0u32; fences.len()];
    for (i, &current) in order.iter().enumerate() {
        let target = fences[current];
        if !target.movable {
            continue;
        }
        let mut y = target.bounds.y;
        for &earlier in &order[..i] {
            let source = fences[earlier];
            if source.display == target.display
                && (source.expanding || offsets[earlier] > 0)
                && source.bounds.x < target.bounds.right()
                && source.bounds.right() > target.bounds.x
            {
                let below = source
                    .bounds
                    .bottom()
                    .saturating_add_unsigned(offsets[earlier])
                    .saturating_add_unsigned(source.gap);
                y = y.max(below);
            }
        }
        let limit = target
            .display
            .bottom()
            .saturating_sub_unsigned(target.bounds.height);
        offsets[current] = y.min(limit).saturating_sub(target.bounds.y).max(0) as u32;
    }
    offsets
}

pub fn alignment_lines(
    bounds: Bounds,
    area: Bounds,
    neighbors: impl Iterator<Item = Bounds>,
    gap: u32,
) -> [Option<Bounds>; 2] {
    let (screen_x, screen_y) = (
        area.x + (area.width / 2) as i32,
        area.y + (area.height / 2) as i32,
    );
    let (x, y, right, bottom) = (bounds.x, bounds.y, bounds.right(), bounds.bottom());
    let mut vertical = if x == area.x {
        Some(x)
    } else if right == area.right() {
        Some(right - 1)
    } else {
        (x + (bounds.width / 2) as i32 == screen_x).then_some(screen_x)
    };
    let mut horizontal = if y == area.y {
        Some(y)
    } else if bottom == area.bottom() {
        Some(bottom - 1)
    } else {
        (y + (bounds.height / 2) as i32 == screen_y).then_some(screen_y)
    };
    for other in neighbors {
        if vertical.is_none() {
            if x == other.x || x == other.right().saturating_add_unsigned(gap) {
                vertical = Some(x);
            } else if right == other.right() || right == other.x.saturating_sub_unsigned(gap) {
                vertical = Some(right - 1);
            }
        }
        if horizontal.is_none() {
            if y == other.y || y == other.bottom().saturating_add_unsigned(gap) {
                horizontal = Some(y);
            } else if bottom == other.bottom() || bottom == other.y.saturating_sub_unsigned(gap) {
                horizontal = Some(bottom - 1);
            }
        }
        if vertical.is_some() && horizontal.is_some() {
            break;
        }
    }
    [
        vertical
            .filter(|&x| area.contains(x, area.y))
            .map(|x| Bounds {
                x,
                width: 1,
                ..area
            }),
        horizontal
            .filter(|&y| area.contains(area.x, y))
            .map(|y| Bounds {
                y,
                height: 1,
                ..area
            }),
    ]
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Edge {
    Top,
    Bottom,
    Left,
    Right,
}

#[derive(Clone, Copy)]
pub struct ItemGrid {
    pub columns: u32,
    pub width: u32,
    pub height: u32,
    pub inset: u32,
}

impl ItemGrid {
    pub fn new(width: u32, inset: u32, min_tile: u32, height: u32) -> Self {
        let room = width.saturating_sub(inset * 2).max(1);
        let columns = (room / min_tile.max(1)).max(1);
        Self {
            columns,
            width: room / columns,
            height,
            inset,
        }
    }

    pub fn limit_columns(mut self, width: u32, maximum: u32) -> Self {
        self.columns = self.columns.min(maximum.max(1));
        self.width = width.saturating_sub(self.inset * 2).max(1) / self.columns;
        self
    }

    pub fn cell(self, index: usize, top: i32) -> Bounds {
        let columns = self.columns as usize;
        Bounds {
            x: (self.inset + (index % columns) as u32 * self.width) as i32,
            y: top + ((index / columns) as u32 * self.height) as i32,
            width: self.width,
            height: self.height,
        }
    }

    pub fn at(self, x: u32, y: u32, top: u32) -> Option<usize> {
        let x = x.checked_sub(self.inset)?;
        let y = y.checked_sub(top)?;
        let column = x / self.width;
        (column < self.columns)
            .then_some((y / self.height) as usize * self.columns as usize + column as usize)
    }

    pub fn content_height(self, count: usize) -> u32 {
        let rows = count.div_ceil(self.columns as usize);
        u32::try_from(rows)
            .unwrap_or(u32::MAX)
            .saturating_mul(self.height)
    }
}

#[derive(Clone, Copy)]
pub struct ItemSection {
    pub start: usize,
    pub label: &'static str,
}

#[derive(Clone, Copy)]
pub struct SectionedGrid<'a> {
    pub grid: ItemGrid,
    pub count: usize,
    pub sections: &'a [ItemSection],
    pub header: u32,
}

impl SectionedGrid<'_> {
    fn spans(self) -> impl Iterator<Item = (std::ops::Range<usize>, u32, Option<&'static str>)> {
        let mut y = 0u32;
        (0..self.sections.len().max(1)).map(move |index| {
            let section = self.sections.get(index);
            let start = section.map_or(0, |section| section.start);
            let end = self
                .sections
                .get(index + 1)
                .map_or(self.count, |next| next.start);
            let label = section.map(|section| section.label);
            let top = y;
            if label.is_some() {
                y = y.saturating_add(self.header);
            }
            y = y.saturating_add(self.grid.content_height(end - start));
            (start..end, top, label)
        })
    }

    pub fn content_height(self) -> u32 {
        self.spans().last().map_or(0, |(range, y, label)| {
            y.saturating_add(self.header * u32::from(label.is_some()))
                .saturating_add(self.grid.content_height(range.len()))
        })
    }

    pub fn headers(self) -> impl Iterator<Item = (u32, &'static str)> {
        self.spans()
            .filter_map(|(_, y, label)| label.map(|label| (y, label)))
    }

    pub fn cell(self, item: usize, top: i32) -> Option<Bounds> {
        self.spans()
            .find(|(range, _, _)| range.contains(&item))
            .map(|(range, y, label)| {
                self.grid.cell(
                    item - range.start,
                    top + (y + self.header * u32::from(label.is_some())) as i32,
                )
            })
    }

    pub fn at(self, x: u32, y: u32, top: u32) -> Option<usize> {
        self.spans().find_map(|(range, section_y, label)| {
            let items_top = top + section_y + self.header * u32::from(label.is_some());
            let inside = self
                .grid
                .at(x, y, items_top)
                .filter(|index| *index < range.len())?;
            Some(range.start + inside)
        })
    }

    pub fn visible(self, viewport: Bounds, top: i32) -> impl Iterator<Item = (usize, Bounds)> {
        self.spans().flat_map(move |(range, y, label)| {
            let start_y = top + (y + self.header * u32::from(label.is_some())) as i32;
            let start_row = viewport.y.saturating_sub(start_y).max(0) as u32 / self.grid.height;
            let start = start_row as usize * self.grid.columns as usize;
            (start..range.len())
                .map(move |index| (range.start + index, self.grid.cell(index, start_y)))
                .take_while(move |(_, cell)| cell.y < viewport.bottom())
        })
    }
}

#[derive(Default)]
pub struct Scroll {
    position: f32,
    target: f32,
}

impl Scroll {
    pub fn pixels(&self) -> u32 {
        self.position.round() as u32
    }

    pub fn by(&mut self, distance: f32, limit: u32, animated: bool) {
        let remaining = self.target - self.position;
        if remaining * distance < 0. {
            self.target = self.position;
        }
        self.target = (self.target + distance).clamp(0., limit as f32);
        if !animated {
            self.position = self.target;
        }
    }

    pub fn jump(&mut self, position: f32, limit: u32) {
        self.target = position.clamp(0., limit as f32);
        self.position = self.target;
    }

    pub fn advance(&mut self, seconds: f32, limit: u32, animated: bool) -> bool {
        self.target = self.target.min(limit as f32);
        self.position = self.position.min(limit as f32);
        if animated {
            let fraction = 1. - (-seconds / 0.065).exp();
            self.position += (self.target - self.position) * fraction;
            if (self.target - self.position).abs() >= 0.5 {
                return true;
            }
        }
        self.position = self.target;
        false
    }
}

#[derive(Clone, Copy)]
pub struct Scrollbar {
    pub track: Bounds,
    pub thumb: Bounds,
    pub limit: u32,
}

impl Scrollbar {
    pub fn new(
        track: Bounds,
        viewport: u32,
        content: u32,
        offset: u32,
        min_thumb: u32,
    ) -> Option<Self> {
        let limit = content.saturating_sub(viewport);
        if limit == 0 || viewport == 0 || track.height <= min_thumb {
            return None;
        }
        let height = ((u64::from(track.height) * u64::from(viewport) / u64::from(content)) as u32)
            .clamp(min_thumb, track.height - 1);
        let travel = track.height - height;
        let displacement =
            (u64::from(travel) * u64::from(offset.min(limit)) / u64::from(limit)) as i32;
        Some(Self {
            track,
            thumb: Bounds {
                y: track.y + displacement,
                height,
                ..track
            },
            limit,
        })
    }

    pub fn offset_at(self, thumb_top: i32) -> f32 {
        let travel = self.track.height - self.thumb.height;
        let distance = thumb_top
            .saturating_sub(self.track.y)
            .clamp(0, travel as i32);
        distance as f32 / travel as f32 * self.limit as f32
    }
}

impl Bounds {
    pub fn overlaps(self, other: Self, gap: u32) -> bool {
        self.width > 0
            && self.height > 0
            && other.width > 0
            && other.height > 0
            && self.x < other.right().saturating_add_unsigned(gap)
            && other.x < self.right().saturating_add_unsigned(gap)
            && self.y < other.bottom().saturating_add_unsigned(gap)
            && other.y < self.bottom().saturating_add_unsigned(gap)
    }

    pub fn right(self) -> i32 {
        self.x.saturating_add_unsigned(self.width)
    }

    pub fn bottom(self) -> i32 {
        self.y.saturating_add_unsigned(self.height)
    }

    pub fn contains(self, x: i32, y: i32) -> bool {
        x >= self.x && x < self.right() && y >= self.y && y < self.bottom()
    }

    pub fn fitted(self, area: Self) -> Self {
        let width = self.width.clamp(1, area.width.max(1));
        let height = self.height.clamp(1, area.height.max(1));
        Self {
            x: self.x.clamp(
                area.x,
                area.right().saturating_sub_unsigned(width).max(area.x),
            ),
            y: self.y.clamp(
                area.y,
                area.bottom().saturating_sub_unsigned(height).max(area.y),
            ),
            width,
            height,
        }
    }

    pub fn transfer(self, source: Self, target: Self) -> Self {
        let scale = |offset: i32, from: u32, to: u32| {
            (f64::from(offset) * f64::from(to) / f64::from(from.max(1))).round() as i32
        };
        // Map the available travel on each screen so edge distances survive the swap.
        let place = |start: i32, origin: i32, target_origin: i32, from, to, size| {
            target_origin.saturating_add(scale(
                start.saturating_sub(origin),
                u32::saturating_sub(from, size),
                u32::saturating_sub(to, size),
            ))
        };
        Self {
            x: place(
                self.x,
                source.x,
                target.x,
                source.width,
                target.width,
                self.width,
            ),
            y: place(
                self.y,
                source.y,
                target.y,
                source.height,
                target.height,
                self.height,
            ),
            ..self
        }
        .fitted(target)
    }

    pub fn snapped(self, area: Self, threshold: u32) -> Option<Edge> {
        [
            (self.y.abs_diff(area.y), Edge::Top),
            (self.bottom().abs_diff(area.bottom()), Edge::Bottom),
            (self.x.abs_diff(area.x), Edge::Left),
            (self.right().abs_diff(area.right()), Edge::Right),
        ]
        .into_iter()
        .filter(|(distance, _)| *distance <= threshold)
        .min_by_key(|(distance, _)| *distance)
        .map(|(_, edge)| edge)
    }

    pub fn snap_center(mut self, area: Self, threshold: u32) -> Self {
        let x = area.x + (area.width as i32 - self.width as i32) / 2;
        let y = area.y + (area.height as i32 - self.height as i32) / 2;
        if self.x.abs_diff(x) <= threshold {
            self.x = x;
        }
        if self.y.abs_diff(y) <= threshold {
            self.y = y;
        }
        self
    }

    pub fn snap_work_area(mut self, area: Self, threshold: u32, resize: bool) -> Self {
        if resize {
            if self.right().abs_diff(area.right()) <= threshold {
                self.width = area.right().saturating_sub(self.x).max(1) as u32;
            }
            if self.bottom().abs_diff(area.bottom()) <= threshold {
                self.height = area.bottom().saturating_sub(self.y).max(1) as u32;
            }
        } else {
            if self.x.abs_diff(area.x) <= threshold {
                self.x = area.x;
            } else if self.right().abs_diff(area.right()) <= threshold {
                self.x = area.right().saturating_sub_unsigned(self.width);
            }
            if self.y.abs_diff(area.y) <= threshold {
                self.y = area.y;
            } else if self.bottom().abs_diff(area.bottom()) <= threshold {
                self.y = area.bottom().saturating_sub_unsigned(self.height);
            }
        }
        self
    }
}

impl Edge {
    pub fn anchor(self, mut bounds: Bounds, area: Bounds) -> Bounds {
        match self {
            Self::Top => bounds.y = area.y,
            Self::Bottom => bounds.y = area.bottom().saturating_sub_unsigned(bounds.height),
            Self::Left => bounds.x = area.x,
            Self::Right => bounds.x = area.right().saturating_sub_unsigned(bounds.width),
        }
        bounds
    }

    pub fn strip(self, mut bounds: Bounds, thickness: u32, length: u32) -> Bounds {
        let (right, bottom) = (bounds.right(), bounds.bottom());
        match self {
            Self::Top | Self::Bottom => {
                bounds.height = bounds.height.min(thickness);
                if self == Self::Bottom {
                    bounds.y = bottom.saturating_sub_unsigned(bounds.height);
                }
            }
            Self::Left | Self::Right => {
                bounds.width = bounds.width.min(thickness);
                bounds.height = bounds.height.min(length);
                if self == Self::Right {
                    bounds.x = right.saturating_sub_unsigned(bounds.width);
                }
            }
        }
        bounds
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icon_grid_uses_the_same_cells_for_painting_and_hit_testing() {
        let grid = ItemGrid::new(340, 9, 88, 74);
        assert_eq!(grid.columns, 3);
        for index in 0..11 {
            let cell = grid.cell(index, 42);
            assert_eq!(
                grid.at(cell.x as u32 + 3, cell.y as u32 + 5, 42),
                Some(index)
            );
        }
        assert_eq!(grid.at(8, 50, 42), None);
        assert_eq!(grid.content_height(11), 296);
    }

    #[test]
    fn fractional_scroll_eases_toward_the_target_and_clamps_to_the_viewport() {
        let mut scroll = Scroll::default();
        scroll.by(7.5, 120, true);
        assert_eq!(scroll.pixels(), 0);
        assert!(scroll.advance(0.016, 120, true));
        assert!((1..8).contains(&scroll.pixels()));
        scroll.by(90., 120, true);
        assert!(!scroll.advance(0.5, 120, true));
        assert_eq!(scroll.pixels(), 98);
        assert!(!scroll.advance(0., 40, false));
        assert_eq!(scroll.pixels(), 40);
    }

    #[test]
    fn scrollbar_only_appears_for_overflow_and_reaches_both_edges() {
        let track = Bounds {
            x: 290,
            y: 42,
            width: 9,
            height: 100,
        };
        assert!(Scrollbar::new(track, 120, 120, 0, 23).is_none());
        let bar = Scrollbar::new(track, 120, 720, 600, 23).unwrap();
        assert_eq!(bar.thumb.height, 23);
        assert_eq!(bar.thumb.bottom(), track.bottom());
        assert_eq!(bar.offset_at(track.y), 0.);
        assert_eq!(bar.offset_at(track.bottom()), 600.);
    }

    #[test]
    fn all_edges_keep_the_titlebar_inside_a_work_area_with_negative_coordinates() {
        let area = Bounds {
            x: -1600,
            y: -400,
            width: 1600,
            height: 900,
        };
        let size = Bounds {
            x: -1400,
            y: -200,
            width: 360,
            height: 240,
        };
        for edge in [Edge::Top, Edge::Bottom, Edge::Left, Edge::Right] {
            let full = edge.anchor(size, area);
            assert_eq!(full.snapped(area, 20), Some(edge));
            let strip = edge.strip(full, 34, 160);
            assert!(full.contains(strip.x, strip.y));
            assert!(full.contains(strip.right() - 1, strip.bottom() - 1));
            assert_eq!(strip.snapped(area, 0), Some(edge));
        }
    }

    #[test]
    fn display_transfer_keeps_proportional_position_and_edge_alignment() {
        let source = Bounds {
            x: -1600,
            y: -400,
            width: 1600,
            height: 900,
        };
        let target = Bounds {
            x: 0,
            y: 0,
            width: 1920,
            height: 1080,
        };
        let fence = Bounds {
            x: -960,
            y: 300,
            width: 320,
            height: 200,
        };
        let transferred = fence.transfer(source, target);
        assert_eq!(
            transferred,
            Bounds {
                x: 800,
                y: 880,
                ..fence
            }
        );
        assert_eq!(transferred.transfer(target, source), fence);
    }

    #[test]
    fn closest_free_position_keeps_clearance_and_rejects_a_full_display() {
        let area = Bounds {
            x: -600,
            y: 0,
            width: 600,
            height: 320,
        };
        let desired = Bounds {
            x: -330,
            y: 80,
            width: 160,
            height: 140,
        };
        let neighbor = Bounds {
            x: -500,
            y: 60,
            width: 244,
            height: 120,
        };
        let neighbor_below = Bounds {
            x: -410,
            y: 180,
            width: 150,
            height: 110,
        };
        let edges = [neighbor, neighbor_below];
        let gap = 8;
        let result = nearest_open(desired, area, &edges, gap).unwrap();
        assert_eq!(result, Bounds { x: -248, ..desired });
        assert_eq!(nearest_open(desired, area, &[area], gap), None);
    }

    #[test]
    fn an_opening_fence_pushes_unlocked_neighbors_until_it_rolls_back() {
        let display = Bounds {
            x: 0,
            y: 0,
            width: 800,
            height: 600,
        };
        let top = PushFence {
            bounds: Bounds {
                x: 5,
                y: 10,
                width: 160,
                height: 160,
            },
            display,
            expanding: true,
            movable: true,
            gap: 8,
        };
        let middle = PushFence {
            bounds: Bounds {
                y: 100,
                height: 65,
                ..top.bounds
            },
            expanding: false,
            ..top
        };
        let bottom = PushFence {
            bounds: Bounds {
                y: 200,
                ..middle.bounds
            },
            ..middle
        };
        let locked = PushFence {
            bounds: Bounds {
                y: 260,
                ..middle.bounds
            },
            movable: false,
            ..middle
        };
        assert_eq!(push_offsets(&[top, middle, bottom, locked]), [0, 78, 51, 0]);
        let closed = PushFence {
            bounds: Bounds {
                height: 32,
                ..top.bounds
            },
            expanding: false,
            ..top
        };
        assert_eq!(push_offsets(&[closed, middle, bottom, locked]), [0; 4]);
    }

    #[test]
    fn guides_follow_the_work_area_center_and_aligned_fence_edges() {
        let area = Bounds {
            x: -1800,
            y: 0,
            width: 1800,
            height: 800,
        };
        let bounds = Bounds {
            x: -1100,
            y: 250,
            width: 400,
            height: 200,
        };
        let other = Bounds {
            x: -660,
            y: 250,
            width: 350,
            height: 200,
        };
        let lines = alignment_lines(bounds, area, std::iter::once(other), 8);
        assert_eq!(
            lines[0],
            Some(Bounds {
                x: -900,
                width: 1,
                ..area
            })
        );
        assert_eq!(
            lines[1],
            Some(Bounds {
                y: 250,
                height: 1,
                ..area
            })
        );
    }

    #[test]
    fn date_headers_break_rows_and_are_skipped_by_hit_testing() {
        let grid = SectionedGrid {
            grid: ItemGrid::new(340, 9, 88, 74),
            count: 6,
            header: 24,
            sections: &[
                ItemSection {
                    start: 0,
                    label: "Today",
                },
                ItemSection {
                    start: 2,
                    label: "Yesterday",
                },
            ],
        };
        assert_eq!(grid.content_height(), 270);
        assert_eq!(
            grid.headers().collect::<Vec<_>>(),
            [(0, "Today"), (98, "Yesterday")]
        );
        let viewport = Bounds {
            x: 0,
            y: 40,
            width: 340,
            height: 110,
        };
        let top = viewport.y - 78;
        let items: Vec<_> = grid.visible(viewport, top).collect();
        assert_eq!(
            items.iter().map(|(index, _)| *index).collect::<Vec<_>>(),
            [0, 1, 2, 3, 4]
        );
        assert_eq!(grid.at(20, 42, 40), None);
        assert_eq!(grid.at(20, 40 + 123, 40), Some(2));
    }
}
