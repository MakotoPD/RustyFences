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
            let fraction = 1. - (-seconds / 0.045).exp();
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
}
