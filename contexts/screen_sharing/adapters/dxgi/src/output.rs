//! DXGI output (monitor) selection.
//!
//! Port of `DxgiOutputSelector` from `LanScreenShare.Media/DxgiOutputSelector.cs`.
//! This module is platform independent so the selection rules are tested on
//! every host, while the actual adapter enumeration lives in the Windows
//! backend.

/// Rectangle in virtual-desktop coordinates.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DxgiOutputRect {
    /// Left edge.
    pub left: i32,
    /// Top edge.
    pub top: i32,
    /// Width in pixels.
    pub width: i32,
    /// Height in pixels.
    pub height: i32,
}

impl DxgiOutputRect {
    /// Creates a rectangle.
    #[must_use]
    pub const fn new(left: i32, top: i32, width: i32, height: i32) -> Self {
        Self {
            left,
            top,
            width,
            height,
        }
    }

    /// Whether the rectangle has a positive size.
    #[must_use]
    pub const fn is_valid(&self) -> bool {
        self.width > 0 && self.height > 0
    }

    /// Whether the point lies inside the rectangle.
    ///
    /// The right and bottom edges are exclusive, matching the reference.
    #[must_use]
    pub fn contains(&self, x: i32, y: i32) -> bool {
        if !self.is_valid() {
            return false;
        }
        let x = i64::from(x);
        let y = i64::from(y);
        let left = i64::from(self.left);
        let top = i64::from(self.top);
        x >= left
            && x < left + i64::from(self.width)
            && y >= top
            && y < top + i64::from(self.height)
    }
}

/// One DXGI output candidate.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DxgiOutputDescriptor {
    /// Zero-based adapter index.
    pub adapter_index: i32,
    /// Zero-based output index inside the adapter.
    pub output_index: i32,
    /// Device name reported by the OS, e.g. `\\.\DISPLAY1`.
    pub device_name: String,
    /// Desktop bounds of the output.
    pub bounds: DxgiOutputRect,
}

/// What the user asked to capture.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DxgiOutputTarget {
    /// Preferred device name (case-insensitive).
    pub device_name: Option<String>,
    /// Preferred monitor index.
    pub monitor_index: i32,
    /// Preferred desktop bounds.
    pub bounds: DxgiOutputRect,
}

/// Selects the best output candidate for a target.
///
/// The reference returns `-1` when there is nothing to select; the port
/// returns [`None`] for the same case. Priority is device name, then exact
/// bounds, then monitor index, then the first output.
#[must_use]
pub fn select_best_index(
    candidates: &[DxgiOutputDescriptor],
    target: &DxgiOutputTarget,
) -> Option<usize> {
    if candidates.is_empty() {
        return None;
    }

    if let Some(index) = find_by_device_name(candidates, target.device_name.as_deref()) {
        return Some(index);
    }
    if let Some(index) = find_by_bounds(candidates, target.bounds) {
        return Some(index);
    }
    if target.monitor_index >= 0 {
        if let Ok(index) = usize::try_from(target.monitor_index) {
            if index < candidates.len() {
                return Some(index);
            }
        }
    }
    Some(0)
}

fn find_by_device_name(
    candidates: &[DxgiOutputDescriptor],
    target_device_name: Option<&str>,
) -> Option<usize> {
    let wanted = target_device_name.filter(|name| !name.is_empty())?;
    candidates
        .iter()
        .position(|candidate| candidate.device_name.eq_ignore_ascii_case(wanted))
}

fn find_by_bounds(
    candidates: &[DxgiOutputDescriptor],
    target_bounds: DxgiOutputRect,
) -> Option<usize> {
    if !target_bounds.is_valid() {
        return None;
    }
    candidates
        .iter()
        .position(|candidate| candidate.bounds == target_bounds)
}

/// Decodes the fixed-size UTF-16 device name of a DXGI output.
///
/// Trailing NUL characters are trimmed like the reference
/// `DeviceName.TrimEnd('\0')`.
#[must_use]
pub fn output_device_name(raw: &[u16; 32]) -> String {
    let end = raw
        .iter()
        .rposition(|&character| character != 0)
        .map_or(0, |index| index + 1);
    String::from_utf16_lossy(&raw[..end])
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    fn output(
        adapter: i32,
        index: i32,
        name: &str,
        bounds: DxgiOutputRect,
    ) -> DxgiOutputDescriptor {
        DxgiOutputDescriptor {
            adapter_index: adapter,
            output_index: index,
            device_name: name.to_owned(),
            bounds,
        }
    }

    fn target(
        device_name: Option<&str>,
        monitor_index: i32,
        bounds: DxgiOutputRect,
    ) -> DxgiOutputTarget {
        DxgiOutputTarget {
            device_name: device_name.map(str::to_owned),
            monitor_index,
            bounds,
        }
    }

    #[test]
    fn target_device_on_secondary_adapter_never_selects_adapter_zero() {
        let candidates = [
            output(0, 0, r"\\.\DISPLAY1", DxgiOutputRect::new(0, 0, 1920, 1080)),
            output(
                1,
                0,
                r"\\.\DISPLAY2",
                DxgiOutputRect::new(1920, 0, 1920, 1080),
            ),
        ];

        let selected = select_best_index(
            &candidates,
            &target(
                Some(r"\\.\display2"),
                0,
                DxgiOutputRect::new(1920, 0, 1920, 1080),
            ),
        )
        .unwrap();

        assert_eq!(selected, 1);
        assert_eq!(candidates[selected].adapter_index, 1);
    }

    #[test]
    fn identical_resolutions_prioritize_device_name_then_bounds_then_index() {
        let candidates = [
            output(0, 0, r"\\.\DISPLAY1", DxgiOutputRect::new(0, 0, 1920, 1080)),
            output(
                0,
                1,
                r"\\.\DISPLAY2",
                DxgiOutputRect::new(1920, 0, 1920, 1080),
            ),
            output(
                1,
                0,
                r"\\.\DISPLAY3",
                DxgiOutputRect::new(3840, 0, 1920, 1080),
            ),
        ];

        let by_name = select_best_index(
            &candidates,
            &target(
                Some(r"\\.\DISPLAY3"),
                0,
                DxgiOutputRect::new(0, 0, 1920, 1080),
            ),
        );
        let by_bounds = select_best_index(
            &candidates,
            &target(None, 0, DxgiOutputRect::new(1920, 0, 1920, 1080)),
        );
        let by_index = select_best_index(
            &candidates,
            &target(Some(r"\\.\MISSING"), 2, DxgiOutputRect::default()),
        );

        assert_eq!((by_name, by_bounds, by_index), (Some(2), Some(1), Some(2)));
        assert_eq!(
            select_best_index(&[], &target(None, 0, DxgiOutputRect::default())),
            None
        );
    }

    #[test]
    fn out_of_range_or_negative_monitor_index_falls_back_to_first_output() {
        let candidates = [output(
            0,
            0,
            r"\\.\DISPLAY1",
            DxgiOutputRect::new(0, 0, 800, 600),
        )];

        assert_eq!(
            select_best_index(&candidates, &target(None, 9, DxgiOutputRect::default())),
            Some(0)
        );
        assert_eq!(
            select_best_index(&candidates, &target(None, -1, DxgiOutputRect::default())),
            Some(0)
        );
    }

    #[test]
    fn invalid_bounds_are_ignored() {
        let candidates = [output(
            0,
            0,
            r"\\.\DISPLAY1",
            DxgiOutputRect::new(0, 0, 800, 600),
        )];
        let invalid = DxgiOutputRect::new(0, 0, 0, 0);

        assert_eq!(
            select_best_index(&candidates, &target(None, 0, invalid)),
            Some(0)
        );
    }

    #[test]
    fn contains_uses_exclusive_right_and_bottom_edges() {
        let bounds = DxgiOutputRect::new(10, 20, 100, 50);

        assert!(bounds.contains(10, 20));
        assert!(bounds.contains(109, 69));
        assert!(!bounds.contains(110, 20));
        assert!(!bounds.contains(10, 70));
        assert!(!DxgiOutputRect::default().contains(0, 0));
    }

    #[test]
    fn device_names_are_trimmed_to_the_last_non_nul_unit() {
        let mut raw = [0_u16; 32];
        for (slot, unit) in raw.iter_mut().zip(r"\\.\DISPLAY2".encode_utf16()) {
            *slot = unit;
        }

        assert_eq!(output_device_name(&raw), r"\\.\DISPLAY2");
        assert_eq!(output_device_name(&[0_u16; 32]), "");
    }
}
