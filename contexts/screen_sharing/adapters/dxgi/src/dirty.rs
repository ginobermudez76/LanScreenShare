//! Dirty-rectangle metadata helpers.
//!
//! `IDXGIOutputDuplication` reports which regions changed since the previous
//! frame. The C# reference ignores that metadata (`AcquireNextFrame(..., out
//! _, ...)`), so the capture loop does too; these helpers are the pure,
//! tested building blocks for a future incremental readback.

/// One dirty rectangle in output coordinates.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DirtyRect {
    /// Left edge (inclusive).
    pub left: i32,
    /// Top edge (inclusive).
    pub top: i32,
    /// Right edge (exclusive).
    pub right: i32,
    /// Bottom edge (exclusive).
    pub bottom: i32,
}

impl DirtyRect {
    /// Creates a rectangle.
    #[must_use]
    pub const fn new(left: i32, top: i32, right: i32, bottom: i32) -> Self {
        Self {
            left,
            top,
            right,
            bottom,
        }
    }

    /// Whether the rectangle covers no pixels.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.right <= self.left || self.bottom <= self.top
    }

    /// Width in pixels, never negative.
    #[must_use]
    pub const fn width(&self) -> i32 {
        let width = self.right.saturating_sub(self.left);
        if width < 0 { 0 } else { width }
    }

    /// Height in pixels, never negative.
    #[must_use]
    pub const fn height(&self) -> i32 {
        let height = self.bottom.saturating_sub(self.top);
        if height < 0 { 0 } else { height }
    }

    /// Smallest rectangle covering both inputs.
    ///
    /// An empty rectangle is treated as absent, so unioning with it is a
    /// no-op instead of pulling the result toward the origin.
    #[must_use]
    pub const fn union(&self, other: &Self) -> Self {
        if self.is_empty() {
            return *other;
        }
        if other.is_empty() {
            return *self;
        }
        Self {
            left: if self.left < other.left {
                self.left
            } else {
                other.left
            },
            top: if self.top < other.top {
                self.top
            } else {
                other.top
            },
            right: if self.right > other.right {
                self.right
            } else {
                other.right
            },
            bottom: if self.bottom > other.bottom {
                self.bottom
            } else {
                other.bottom
            },
        }
    }
}

/// Unions every non-empty rectangle, or returns [`None`] when there is none.
#[must_use]
pub fn union_dirty_rects(rects: &[DirtyRect]) -> Option<DirtyRect> {
    rects
        .iter()
        .filter(|rect| !rect.is_empty())
        .copied()
        .reduce(|accumulated, rect| accumulated.union(&rect))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    #[test]
    fn empty_inputs_produce_no_region() {
        assert_eq!(union_dirty_rects(&[]), None);
        assert_eq!(
            union_dirty_rects(&[DirtyRect::new(10, 10, 10, 20), DirtyRect::new(5, 5, 4, 4)]),
            None
        );
    }

    #[test]
    fn overlapping_rectangles_collapse_to_their_bounding_box() {
        let union =
            union_dirty_rects(&[DirtyRect::new(0, 0, 10, 10), DirtyRect::new(5, 5, 20, 15)])
                .unwrap();

        assert_eq!(union, DirtyRect::new(0, 0, 20, 15));
        assert_eq!((union.width(), union.height()), (20, 15));
    }

    #[test]
    fn disjoint_rectangles_union_to_a_covering_region() {
        let union = union_dirty_rects(&[
            DirtyRect::new(100, 100, 110, 110),
            DirtyRect::new(0, 0, 5, 5),
        ])
        .unwrap();

        assert_eq!(union, DirtyRect::new(0, 0, 110, 110));
    }

    #[test]
    fn empty_rectangles_do_not_pull_the_union() {
        let union = union_dirty_rects(&[
            DirtyRect::new(0, 0, 0, 0),
            DirtyRect::new(50, 60, 70, 80),
            DirtyRect::new(1, 1, 1, 1),
        ])
        .unwrap();

        assert_eq!(union, DirtyRect::new(50, 60, 70, 80));
    }
}
