#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct NativeRect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl NativeRect {
    #[must_use]
    pub fn width(self) -> u32 {
        self.right.saturating_sub(self.left) as u32
    }

    #[must_use]
    pub fn height(self) -> u32 {
        self.bottom.saturating_sub(self.top) as u32
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PixelRect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

#[must_use]
pub fn screen_rect_to_screenshot(element: NativeRect, window: NativeRect) -> PixelRect {
    PixelRect {
        x: f64::from(element.left - window.left),
        y: f64::from(element.top - window.top),
        width: f64::from(element.right.saturating_sub(element.left)),
        height: f64::from(element.bottom.saturating_sub(element.top)),
    }
}

#[cfg(test)]
mod tests {
    use super::{screen_rect_to_screenshot, NativeRect, PixelRect};

    #[test]
    fn maps_physical_coordinates_at_100_and_150_percent_dpi() {
        let element = NativeRect {
            left: 250,
            top: 175,
            right: 400,
            bottom: 250,
        };
        let window = NativeRect {
            left: 100,
            top: 100,
            right: 1000,
            bottom: 700,
        };
        let expected = PixelRect {
            x: 150.0,
            y: 75.0,
            width: 150.0,
            height: 75.0,
        };
        assert_eq!(screen_rect_to_screenshot(element, window), expected);
        // Per-monitor-aware UIA and DWM both report physical pixels. DPI is
        // carried separately as screen.scale and must not be applied twice.
        assert_eq!(screen_rect_to_screenshot(element, window), expected);
    }

    #[test]
    fn handles_negative_virtual_screen_origins() {
        assert_eq!(
            screen_rect_to_screenshot(
                NativeRect {
                    left: -1750,
                    top: 120,
                    right: -1650,
                    bottom: 170,
                },
                NativeRect {
                    left: -1920,
                    top: 0,
                    right: -960,
                    bottom: 700,
                },
            ),
            PixelRect {
                x: 170.0,
                y: 120.0,
                width: 100.0,
                height: 50.0,
            }
        );
    }
}
