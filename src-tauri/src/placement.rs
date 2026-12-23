//! Where windows go, in the logical units the window builder takes.

use tauri::{PhysicalPosition, PhysicalSize};

use crate::capture::Selection;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl Frame {
    /// From the physical pixels a window or a display reports.
    pub fn logical(position: PhysicalPosition<i32>, size: PhysicalSize<u32>, scale: f64) -> Self {
        let position = position.to_logical::<f64>(scale);
        let size = size.to_logical::<f64>(scale);
        Self {
            x: position.x,
            y: position.y,
            width: size.width,
            height: size.height,
        }
    }

    /// The same place, but for the rounding between units.
    pub fn is_near(&self, other: &Frame) -> bool {
        [
            self.x - other.x,
            self.y - other.y,
            self.width - other.width,
            self.height - other.height,
        ]
        .iter()
        .all(|apart| apart.abs() <= 1.0)
    }

    fn right(&self) -> f64 {
        self.x + self.width
    }

    fn bottom(&self) -> f64 {
        self.y + self.height
    }

    fn holds(&self, other: &Frame) -> bool {
        other.x >= self.x
            && other.y >= self.y
            && other.right() <= self.right()
            && other.bottom() <= self.bottom()
    }
}

pub const EDITOR_MIN: (f64, f64) = (640.0, 420.0);
pub const EDITOR_MAX: (f64, f64) = (1100.0, 760.0);
/// Clear of the screen's edges, and of a menu bar at the top.
const MARGIN: f64 = 12.0;
const TOP: f64 = 44.0;
const TITLE_BAR: f64 = 28.0;
/// Room around the picture for the editor's tools and status line.
const AROUND: (f64, f64) = (48.0, 180.0);
const SHELF: (f64, f64) = (400.0, 520.0);
const ISLAND: (f64, f64) = (120.0, 20.0);
/// Wide enough for the short toolbar in two rows.
const COMPACT_WIDTH: f64 = 760.0;

/// The selected part of `screen`, from an overlay page of `view` CSS pixels.
pub fn region(screen: Frame, view: (f64, f64), selection: Selection) -> Frame {
    let (across, down) = (screen.width / view.0, screen.height / view.1);
    Frame {
        x: screen.x + selection.x * across,
        y: screen.y + selection.y * down,
        width: selection.width * across,
        height: selection.height * down,
    }
}

/// The editor beside what was just captured, on the same screen. Position is
/// the outer corner and size is the content, as the window builder wants them.
pub fn preview(screen: Frame, region: Frame) -> Frame {
    let area = Frame {
        x: screen.x + MARGIN,
        y: screen.y + TOP,
        width: (screen.width - 2.0 * MARGIN).max(1.0),
        height: (screen.height - TOP - MARGIN).max(1.0),
    };
    let width = (region.width + AROUND.0)
        .clamp(COMPACT_WIDTH, EDITOR_MAX.0)
        .min(area.width);
    let content = (region.height + AROUND.1)
        .clamp(EDITOR_MIN.1, EDITOR_MAX.1)
        .min((area.height - TITLE_BAR).max(1.0));
    let height = content + TITLE_BAR;

    // Never empty: the window is no larger than the area.
    let along = |at: f64, from: f64, room: f64| at.clamp(from, from + room.max(0.0));
    let x = along(region.x, area.x, area.width - width);
    let y = along(region.y, area.y, area.height - height);
    let beside = [
        (region.right() + MARGIN, y),
        (region.x - MARGIN - width, y),
        (x, region.bottom() + MARGIN),
        (x, region.y - MARGIN - height),
    ];
    let (x, y) = beside
        .into_iter()
        .find(|&(x, y)| {
            area.holds(&Frame {
                x,
                y,
                width,
                height,
            })
        })
        .unwrap_or((x, y));
    Frame {
        x,
        y,
        width,
        height: content,
    }
}

/// The shelf at the top of the usable area, in the middle.
pub fn shelf(area: Frame) -> Frame {
    let width = SHELF.0.min(area.width);
    let height = SHELF.1.min((area.height - TITLE_BAR).max(1.0));
    Frame {
        x: area.x + (area.width - width) / 2.0,
        y: area.y,
        width,
        height,
    }
}

/// What is left of a display's top edge beside its notch, and how far down
/// the notch reaches. All zero without one.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Notch {
    pub left: f64,
    pub right: f64,
    pub height: f64,
}

/// The island below the notch, or a tab at the top of `work` without one.
pub fn island(screen: Frame, work: Frame, notch: Notch) -> Frame {
    let across = screen.width - notch.left - notch.right;
    if notch.height > 0.0 && notch.left > 0.0 && notch.right > 0.0 && across > 0.0 {
        return Frame {
            x: screen.x + notch.left,
            y: screen.y + notch.height,
            width: across,
            height: ISLAND.1,
        };
    }
    Frame {
        x: work.x + (work.width - ISLAND.0) / 2.0,
        y: work.y,
        width: ISLAND.0,
        height: ISLAND.1,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LAPTOP: Frame = Frame {
        x: 0.0,
        y: 0.0,
        width: 1728.0,
        height: 1117.0,
    };
    /// Left of the main screen, and higher.
    const EXTERNAL: Frame = Frame {
        x: -2560.0,
        y: -300.0,
        width: 2560.0,
        height: 1440.0,
    };

    fn at(x: f64, y: f64, width: f64, height: f64) -> Frame {
        Frame {
            x,
            y,
            width,
            height,
        }
    }

    fn outer(window: Frame) -> Frame {
        Frame {
            height: window.height + TITLE_BAR,
            ..window
        }
    }

    fn overlap(a: &Frame, b: &Frame) -> bool {
        a.x < b.right() && b.x < a.right() && a.y < b.bottom() && b.y < a.bottom()
    }

    #[test]
    fn a_selection_lands_on_its_own_screen() {
        let selection = Selection {
            x: 100.0,
            y: 50.0,
            width: 200.0,
            height: 80.0,
        };
        assert_eq!(
            region(EXTERNAL, (2560.0, 1440.0), selection),
            at(-2460.0, -250.0, 200.0, 80.0)
        );
        // A page whose pixels are half the size of the screen's units.
        assert_eq!(
            region(LAPTOP, (3456.0, 2234.0), selection),
            at(50.0, 25.0, 100.0, 40.0)
        );
    }

    #[test]
    fn the_preview_opens_beside_the_region_without_covering_it() {
        for screen in [LAPTOP, EXTERNAL] {
            let middle = screen.x + screen.width / 2.0;
            for region in [
                at(screen.x + 40.0, screen.y + 100.0, 300.0, 200.0),
                at(screen.right() - 340.0, screen.y + 100.0, 300.0, 200.0),
                at(middle - 700.0, screen.y + 60.0, 1400.0, 120.0),
                at(middle - 700.0, screen.bottom() - 160.0, 1400.0, 120.0),
            ] {
                let window = outer(preview(screen, region));
                assert!(screen.holds(&window), "{window:?} on {screen:?}");
                assert!(!overlap(&window, &region), "{window:?} over {region:?}");
            }
        }
    }

    #[test]
    fn a_region_with_no_room_beside_it_still_gets_the_whole_preview() {
        for screen in [LAPTOP, EXTERNAL, at(0.0, 0.0, 800.0, 600.0)] {
            let window = outer(preview(screen, screen));
            assert!(screen.holds(&window), "{window:?} on {screen:?}");
        }
    }

    #[test]
    fn the_shelf_hangs_from_the_top_of_its_own_display() {
        assert_eq!(shelf(EXTERNAL), at(-1480.0, -300.0, 400.0, 520.0));
        let small = at(0.0, 25.0, 360.0, 300.0);
        assert!(small.holds(&outer(shelf(small))));
    }

    /// A 14-inch laptop: the menu bar is as high as the notch.
    const NOTCHED: Frame = Frame {
        x: 0.0,
        y: 0.0,
        width: 1512.0,
        height: 982.0,
    };
    const NOTCH: Notch = Notch {
        left: 663.0,
        right: 664.0,
        height: 32.0,
    };

    #[test]
    fn the_island_hangs_from_the_notch_and_is_as_wide() {
        let work = at(0.0, 33.0, 1512.0, 949.0);
        assert_eq!(island(NOTCHED, work, NOTCH), at(663.0, 32.0, 185.0, 20.0));
        // The Dock on the left narrows the work area, not the screen.
        let docked = at(80.0, 33.0, 1432.0, 949.0);
        assert_eq!(island(NOTCHED, docked, NOTCH), island(NOTCHED, work, NOTCH));
    }

    #[test]
    fn without_a_notch_the_island_is_a_tab_under_the_menu_bar() {
        let none = Notch::default();
        let work = at(-2560.0, -275.0, 2560.0, 1415.0);
        assert_eq!(
            island(EXTERNAL, work, none),
            at(-1340.0, -275.0, 120.0, 20.0)
        );
    }

    #[test]
    fn a_notch_that_makes_no_sense_counts_as_none() {
        let work = at(0.0, 33.0, 1512.0, 949.0);
        let tab = island(NOTCHED, work, Notch::default());
        for notch in [
            Notch { left: 0.0, ..NOTCH },
            Notch {
                right: 0.0,
                ..NOTCH
            },
            Notch {
                height: 0.0,
                ..NOTCH
            },
            Notch {
                left: 900.0,
                right: 900.0,
                height: 32.0,
            },
        ] {
            assert_eq!(island(NOTCHED, work, notch), tab, "{notch:?}");
        }
    }

    #[test]
    fn the_preview_grows_with_the_region_within_the_editors_limits() {
        let small = preview(EXTERNAL, at(-2000.0, 0.0, 20.0, 20.0));
        assert_eq!((small.width, small.height), (COMPACT_WIDTH, EDITOR_MIN.1));
        let medium = preview(EXTERNAL, at(-2000.0, 0.0, 900.0, 400.0));
        assert_eq!((medium.width, medium.height), (948.0, 580.0));
        let large = preview(EXTERNAL, EXTERNAL);
        assert_eq!((large.width, large.height), EDITOR_MAX);
    }
}
