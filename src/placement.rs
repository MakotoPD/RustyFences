use crate::layout::Bounds;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Edge {
    Top,
    Bottom,
    Left,
    Right,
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
