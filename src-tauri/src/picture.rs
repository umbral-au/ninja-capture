//! What was captured and what may leave the app are different types, so
//! handing out an original by mistake does not compile. Only `press` makes a
//! `Final`, after it has checked that every cover in the draft is in the
//! picture. Neither type can be printed or serialised.

use std::fmt;

use image::RgbaImage;
use serde::Deserialize;

/// The editor's `#121413`.
const COVER: [u8; 3] = [18, 20, 19];
/// A canvas may round a colour while it converts between colour spaces. The
/// cover still has to be one colour throughout, so nothing shows through.
const ROUNDING: u8 = 3;

/// Pixels as captured. Only the editor's own window may read them, to draw
/// them under the marks.
pub struct Original {
    png: Vec<u8>,
    size: (u32, u32),
}

impl Original {
    pub fn new(png: Vec<u8>) -> Self {
        let size = crate::export::png_dimensions(&png);
        Self { png, size }
    }

    pub fn for_editor(&self) -> Vec<u8> {
        self.png.clone()
    }

    pub fn size(&self) -> (u32, u32) {
        self.size
    }

    pub fn bytes(&self) -> usize {
        self.png.len()
    }

    /// The picture as captured, for a capture that has no marks.
    pub fn unmarked(&self) -> Final {
        Final(self.png.clone())
    }
}

/// A flattened picture whose covers were checked. Copy, Save, attachments and
/// the shelf accept nothing else.
#[derive(Clone)]
pub struct Final(Vec<u8>);

impl Final {
    pub fn png(&self) -> &[u8] {
        &self.0
    }

    /// Small enough to list. Made from the finished picture, so it cannot show
    /// what a cover hides.
    pub fn thumbnail(&self, longest: u32) -> anyhow::Result<Vec<u8>> {
        let image = image::load_from_memory_with_format(&self.0, image::ImageFormat::Png)?;
        if image.width().max(image.height()) <= longest {
            return Ok(self.0.clone());
        }
        crate::capture::encode_png(&image.thumbnail(longest, longest).into_rgba8())
    }

    #[cfg(test)]
    pub fn fixture(bytes: &[u8]) -> Self {
        Self(bytes.to_vec())
    }
}

/// Why a picture may not leave the app.
#[derive(Debug, PartialEq)]
pub enum Refused {
    Draft,
    Picture,
    Size,
    Uncovered,
}

impl fmt::Display for Refused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Draft => "The marks could not be read, so nothing left Capture.",
            Self::Picture => "The finished picture could not be read, so nothing left Capture.",
            Self::Size => {
                "The finished picture does not match this capture, so nothing left Capture."
            }
            Self::Uncovered => {
                "A cover is missing from the finished picture, so nothing left Capture. Undo it, \
                 draw it again and retry."
            }
        })
    }
}

/// Accept the picture the editor flattened, once every cover in `draft` is
/// solid in it. The editor cannot forget to mention a cover, because they are
/// read from the same marks it restores.
pub fn press(png: Vec<u8>, size: (u32, u32), draft: Option<&str>) -> Result<Final, Refused> {
    let covers = match draft {
        Some(draft) => Marks::read(draft)?.covers,
        None => Vec::new(),
    };
    let actual = crate::export::png_dimensions(&png);
    if actual == (0, 0) {
        return Err(Refused::Picture);
    }
    if actual != size {
        return Err(Refused::Size);
    }
    if !covers.is_empty() {
        let image = image::load_from_memory_with_format(&png, image::ImageFormat::Png)
            .map_err(|_| Refused::Picture)?
            .into_rgba8();
        if !covers.iter().all(|cover| cover.hides(&image)) {
            return Err(Refused::Uncovered);
        }
    }
    Ok(Final(png))
}

/// The marks a draft shows now. Undone and redoable ones do not count.
#[derive(Debug, Default, PartialEq)]
pub struct Marks {
    pub count: usize,
    pub covers: Vec<Cover>,
}

impl Marks {
    pub fn read(draft: &str) -> Result<Self, Refused> {
        let draft: Draft = serde_json::from_str(draft).map_err(|_| Refused::Draft)?;
        let frame = draft.frames.get(draft.current).ok_or(Refused::Draft)?;
        let mut marks = Self {
            count: frame.len(),
            covers: Vec::new(),
        };
        for &index in frame {
            let mark = draft.marks.get(index).ok_or(Refused::Draft)?;
            if let Mark::Redact { x1, y1, x2, y2 } = *mark {
                marks.covers.extend(Cover::new(x1, y1, x2, y2));
            }
        }
        Ok(marks)
    }
}

/// The parts of the editor's draft that decide what may leave.
#[derive(Deserialize)]
struct Draft {
    marks: Vec<Mark>,
    frames: Vec<Vec<usize>>,
    current: usize,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
enum Mark {
    Redact {
        x1: f64,
        y1: f64,
        x2: f64,
        y2: f64,
    },
    #[serde(other)]
    Other,
}

/// Every whole pixel a Redact mark touches, as the editor rounds it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cover {
    left: u32,
    top: u32,
    right: u32,
    bottom: u32,
}

impl Cover {
    /// `None` for a mark without an area, which the editor does not draw.
    fn new(x1: f64, y1: f64, x2: f64, y2: f64) -> Option<Self> {
        if x1 == x2 || y1 == y2 {
            return None;
        }
        // The casts saturate, so a coordinate off the picture stays off it.
        Some(Self {
            left: x1.min(x2).floor() as u32,
            top: y1.min(y2).floor() as u32,
            right: x1.max(x2).ceil() as u32,
            bottom: y1.max(y2).ceil() as u32,
        })
    }

    fn hides(&self, image: &RgbaImage) -> bool {
        let right = self.right.min(image.width());
        let bottom = self.bottom.min(image.height());
        if self.left >= right || self.top >= bottom {
            // Nothing of it is on the picture, so there is nothing to hide.
            return true;
        }
        let first = *image.get_pixel(self.left, self.top);
        let solid = first.0[3] == u8::MAX
            && COVER
                .iter()
                .zip(first.0)
                .all(|(want, got)| want.abs_diff(got) <= ROUNDING);
        solid
            && (self.top..bottom)
                .all(|y| (self.left..right).all(|x| *image.get_pixel(x, y) == first))
    }
}

#[cfg(test)]
pub mod tests {
    use image::Rgba;

    use super::*;

    const SECRET: Rgba<u8> = Rgba([200, 30, 90, 255]);
    const SOLID: Rgba<u8> = Rgba([18, 20, 19, 255]);
    const SIZE: (u32, u32) = (12, 8);

    /// One Redact mark over (2, 1) to (7, 5), as the editor stores it.
    pub const COVERED: &str = r##"{"marks":[{"kind":"redact","color":"#ff3b30","width":4,"x1":6.4,"y1":4.2,"x2":2.6,"y2":1}],"frames":[[],[0]],"current":1}"##;

    pub fn png(image: &RgbaImage) -> Vec<u8> {
        crate::capture::encode_png(image).unwrap()
    }

    fn secret() -> RgbaImage {
        RgbaImage::from_pixel(SIZE.0, SIZE.1, SECRET)
    }

    fn cover(image: &mut RgbaImage, colour: Rgba<u8>) {
        for y in 1..5 {
            for x in 2..7 {
                image.put_pixel(x, y, colour);
            }
        }
    }

    /// The picture that goes with `COVERED`.
    pub fn covered() -> Vec<u8> {
        let mut image = secret();
        cover(&mut image, SOLID);
        png(&image)
    }

    fn refusal(png: Vec<u8>, draft: Option<&str>) -> Option<Refused> {
        press(png, SIZE, draft).err()
    }

    #[test]
    fn a_picture_with_its_cover_may_leave() {
        let finished = press(covered(), SIZE, Some(COVERED)).unwrap();
        assert_eq!(finished.png(), covered());
    }

    #[test]
    fn a_picture_without_the_cover_it_should_have_is_refused() {
        assert_eq!(
            refusal(png(&secret()), Some(COVERED)),
            Some(Refused::Uncovered)
        );
    }

    #[test]
    fn one_pixel_showing_through_a_cover_is_enough_to_refuse_it() {
        // The far corners are where rounding the other way would leave a gap.
        for (x, y) in [(2, 1), (6, 1), (2, 4), (6, 4), (4, 3)] {
            let mut image = secret();
            cover(&mut image, SOLID);
            image.put_pixel(x, y, SECRET);
            assert_eq!(
                refusal(png(&image), Some(COVERED)),
                Some(Refused::Uncovered),
                "({x}, {y})"
            );
            // Faint is still legible once somebody turns up the contrast.
            image.put_pixel(x, y, Rgba([19, 20, 19, 255]));
            assert_eq!(
                refusal(png(&image), Some(COVERED)),
                Some(Refused::Uncovered),
                "({x}, {y})"
            );
        }
    }

    #[test]
    fn a_cover_has_to_be_opaque_and_the_cover_colour() {
        for colour in [Rgba([18, 20, 19, 254]), SECRET, Rgba([18, 20, 40, 255])] {
            let mut image = secret();
            cover(&mut image, colour);
            assert_eq!(
                refusal(png(&image), Some(COVERED)),
                Some(Refused::Uncovered)
            );
        }
    }

    #[test]
    fn a_canvas_that_rounds_the_whole_cover_alike_is_accepted() {
        let mut image = secret();
        cover(&mut image, Rgba([19, 21, 18, 255]));
        assert_eq!(refusal(png(&image), Some(COVERED)), None);
    }

    #[test]
    fn a_picture_of_another_capture_is_refused() {
        let other = RgbaImage::from_pixel(SIZE.0 + 1, SIZE.1, SOLID);
        assert_eq!(refusal(png(&other), None), Some(Refused::Size));
        assert_eq!(refusal(b"not a png".to_vec(), None), Some(Refused::Picture));
    }

    #[test]
    fn marks_that_cannot_be_read_are_never_taken_for_no_covers() {
        for draft in [
            "",
            "{}",
            r#"{"marks":[],"frames":[[0]],"current":0}"#,
            r#"{"marks":[],"frames":[],"current":0}"#,
            r#"{"marks":[{"kind":"redact","x1":1,"y1":1,"x2":null,"y2":4}],"frames":[[0]],"current":0}"#,
            r#"{"marks":[{"x1":1}],"frames":[[0]],"current":0}"#,
        ] {
            assert_eq!(
                refusal(covered(), Some(draft)),
                Some(Refused::Draft),
                "{draft}"
            );
        }
    }

    #[test]
    fn only_the_marks_on_show_count() {
        let undone = COVERED.replace(r#""current":1"#, r#""current":0"#);
        assert_eq!(Marks::read(&undone), Ok(Marks::default()));
        assert_eq!(refusal(png(&secret()), Some(&undone)), None);

        let mixed = r##"{"marks":[
            {"kind":"pen","color":"#ff3b30","width":4,"points":[1,2,3,4]},
            {"kind":"text","color":"#ff3b30","width":4,"x":1,"y":2,"text":"redact"},
            {"kind":"redact","color":"#ff3b30","width":4,"x1":3,"y1":3,"x2":3,"y2":9}
        ],"frames":[[0,1,2]],"current":0}"##;
        let marks = Marks::read(mixed).unwrap();
        assert_eq!(marks.count, 3);
        assert!(
            marks.covers.is_empty(),
            "a cover without a width covers nothing"
        );
    }

    #[test]
    fn a_cover_that_reaches_the_edge_is_checked_up_to_it() {
        let draft = r#"{"marks":[{"kind":"redact","x1":0,"y1":0,"x2":12,"y2":8}],"frames":[[0]],"current":0}"#;
        let mut image = RgbaImage::from_pixel(SIZE.0, SIZE.1, SOLID);
        assert_eq!(refusal(png(&image), Some(draft)), None);
        image.put_pixel(11, 7, SECRET);
        assert_eq!(refusal(png(&image), Some(draft)), Some(Refused::Uncovered));
    }

    #[test]
    fn a_thumbnail_shows_the_cover_and_not_what_is_under_it() {
        let size = (400, 200);
        let mut image = RgbaImage::from_pixel(size.0, size.1, SECRET);
        for y in 0..200 {
            for x in 0..200 {
                image.put_pixel(x, y, SOLID);
            }
        }
        let draft = r#"{"marks":[{"kind":"redact","x1":0,"y1":0,"x2":200,"y2":200}],"frames":[[0]],"current":0}"#;
        let finished = press(png(&image), size, Some(draft)).unwrap();
        let small = image::load_from_memory(&finished.thumbnail(100).unwrap())
            .unwrap()
            .into_rgba8();
        assert_eq!(small.dimensions(), (100, 50));
        assert_eq!(small.get_pixel(10, 25), &SOLID);
        assert_eq!(small.get_pixel(90, 25), &SECRET);
    }
}
