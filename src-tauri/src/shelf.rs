//! Recent captures with their marks, held only in memory. Work nobody has
//! copied or saved is never pushed out to make room: the next capture is
//! refused instead, before the screen freezes.

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::Serialize;

use crate::picture::{Final, Marks, Original, Refused};

pub const LIMIT: usize = 12;
/// Compressed pictures, originals included.
pub const MAX_BYTES: usize = 256 * 1024 * 1024;
/// How long a capture stays after it was last copied, saved or let go.
pub const KEEP_MS: u64 = 8 * 60 * 60 * 1000;

pub const FULL: &str = "The shelf is full of captures you have not copied or saved. Copy, save or \
                        remove one first.";
pub const GONE: &str = "That capture is no longer on the shelf.";
pub const CHANGED: &str = "The marks changed since this picture was made.";
pub const UNFINISHED: &str = "Open this capture in the editor first, so its marks are in the \
                              picture.";

/// Why ending the process loses something, to finish a warning with. See
/// `export::serving` for Linux.
pub const AT_RISK: &str = if cfg!(target_os = "linux") {
    "at least one is pinned, has not been copied or saved, or is only on the clipboard, which \
     can empty when Axio Capture ends."
} else {
    "at least one is pinned or has not been copied or saved."
};

/// The wall clock, so a night asleep counts towards `KEEP_MS`.
pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_millis() as u64)
        .unwrap_or(0)
}

/// Copies that already left, so a cover added later can say they lack it.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Exports {
    pub clipboard: bool,
    pub files: Vec<String>,
}

pub enum Export {
    Clipboard,
    File(String),
}

/// The marks a capture had at one moment. Copying and saving take a while, so
/// what they report belongs to the marks they started with.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Edition(u64);

pub struct Item {
    pub id: u64,
    pub taken: u64,
    pub original: Original,
    /// The editor's marks and undo history. Never written to disk.
    pub draft: Option<String>,
    /// `draft` flattened and checked. `None` until the editor has sent it.
    finished: Option<Final>,
    pub exports: Exports,
    /// The marks it was last saved with.
    saved: Option<Edition>,
    pub pinned: bool,
    /// Somebody asked to keep it, so only copying or saving settles it.
    kept: bool,
    /// When it stopped being work somebody could lose. `None` until then.
    settled: Option<u64>,
    /// Changes with the picture, so a list knows to show it again.
    revision: u64,
    /// Rises with every change of the marks.
    edition: u64,
}

impl Item {
    fn new(png: Vec<u8>, now: u64) -> Self {
        static NEXT_ID: AtomicU64 = AtomicU64::new(1);
        Self {
            id: NEXT_ID.fetch_add(1, Ordering::Relaxed),
            taken: now,
            original: Original::new(png),
            draft: None,
            finished: None,
            exports: Exports::default(),
            saved: None,
            pinned: false,
            kept: false,
            settled: None,
            revision: 0,
            edition: 0,
        }
    }

    pub fn edition(&self) -> Edition {
        Edition(self.edition)
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn is_ready(&self) -> bool {
        self.draft.is_none() || self.finished.is_some()
    }

    pub fn used(&self) -> bool {
        self.settled.is_some()
    }

    /// What Copy and Save hand out. A capture with marks has nothing to hand
    /// out until they are flattened, rather than its original.
    pub fn finished(&self) -> Option<Final> {
        match self.draft {
            None => Some(self.original.unmarked()),
            Some(_) => self.finished.clone(),
        }
    }

    pub fn marks(&self) -> Option<Marks> {
        match &self.draft {
            None => Some(Marks::default()),
            Some(draft) => Marks::read(draft).ok(),
        }
    }

    /// When it leaves by itself, if it does.
    pub fn leaves(&self) -> Option<u64> {
        self.settled
            .filter(|_| !self.pinned)
            .map(|settled| settled.saturating_add(KEEP_MS))
    }

    /// May make way for a new capture.
    fn spare(&self) -> bool {
        self.used() && !self.pinned
    }

    fn bytes(&self) -> usize {
        self.original.bytes()
            + self.draft.as_ref().map_or(0, String::len)
            + self.finished.as_ref().map_or(0, |it| it.png().len())
    }
}

#[derive(Default)]
pub struct Shelf {
    /// Oldest first.
    items: Vec<Item>,
    /// The one in the editor. It never leaves by itself.
    open: Option<u64>,
    /// The last copy, until the same picture is saved. The clipboard can still
    /// hold it after the capture has left the shelf.
    only_copied: Option<(u64, Edition)>,
    /// Rises whenever there is more to lose than before.
    work: u64,
}

impl Shelf {
    /// Newest first.
    pub fn items(&self) -> impl Iterator<Item = &Item> {
        self.items.iter().rev()
    }

    pub fn get(&self, id: u64) -> Option<&Item> {
        self.items.iter().find(|item| item.id == id)
    }

    /// What the editor shows: the open capture, or else the newest.
    pub fn current(&self) -> Option<&Item> {
        self.open
            .and_then(|id| self.get(id))
            .or_else(|| self.items.last())
    }

    /// Changes whenever more work could be lost, and is `None` when nothing
    /// could. Pinned captures count, because somebody asked to keep them. So
    /// does the last copy while this process is `serving` it, unless the same
    /// picture was saved.
    pub fn at_risk(&self, serving: bool) -> Option<u64> {
        let work = self.items.iter().any(|item| !item.used() || item.pinned);
        (work || serving && self.only_copied.is_some()).then_some(self.work)
    }

    pub fn is_open(&self, id: u64) -> bool {
        self.open == Some(id)
    }

    /// Whether another capture fits without losing work.
    pub fn has_room(&mut self, now: u64) -> bool {
        self.expire(now);
        let kept: Vec<usize> = self
            .items
            .iter()
            .filter(|item| !item.spare())
            .map(Item::bytes)
            .collect();
        kept.len() < LIMIT && kept.iter().sum::<usize>() < MAX_BYTES
    }

    /// `add`, unless there is no room. Two programs may open a file at once.
    pub fn add_if_room(&mut self, png: Vec<u8>, now: u64) -> Option<u64> {
        self.has_room(now).then(|| self.add(png, now))
    }

    /// Put a new capture on the shelf and in the editor. Only used captures
    /// make way, so ask `has_room` first: this one is never turned away.
    pub fn add(&mut self, png: Vec<u8>, now: u64) -> u64 {
        self.expire(now);
        // The editor puts the capture it shows away before it loads this one.
        self.open = None;
        let item = Item::new(png, now);
        let id = item.id;
        while self.items.len() >= LIMIT
            || self.items.iter().map(Item::bytes).sum::<usize>() + item.bytes() > MAX_BYTES
        {
            let Some(oldest) = self
                .items
                .iter()
                .filter(|item| item.spare())
                .min_by_key(|item| item.settled)
                .map(|item| item.id)
            else {
                break;
            };
            self.items.retain(|item| item.id != oldest);
        }
        self.items.push(item);
        self.open = Some(id);
        self.work += 1;
        id
    }

    pub fn open(&mut self, id: u64) -> Result<(), String> {
        self.get(id).ok_or(GONE)?;
        self.open = Some(id);
        Ok(())
    }

    /// The marks as they are now. The picture that goes with them follows once
    /// the editor flattens it, and until then there is none to hand out.
    pub fn mark(&mut self, id: u64, draft: Option<String>) -> Result<(), String> {
        let item = self.item(id)?;
        if item.draft == draft {
            return Ok(());
        }
        item.draft = draft;
        item.finished = None;
        item.settled = None;
        item.revision += 1;
        item.edition += 1;
        self.work += 1;
        Ok(())
    }

    /// Store the marks with their flattened picture. The marks stay when the
    /// picture is refused.
    pub fn finish(
        &mut self,
        id: u64,
        draft: Option<String>,
        pressed: Result<Final, Refused>,
    ) -> Result<Final, String> {
        self.mark(id, draft)?;
        let item = self.item(id)?;
        let finished = pressed.map_err(|refused| refused.to_string())?;
        if item.draft.is_some() {
            item.finished = Some(finished.clone());
            item.revision += 1;
        }
        Ok(finished)
    }

    /// The picture for marks the shelf already has. It is made in the
    /// background, so one that arrives after the marks changed is refused: it
    /// would bring back the old ones and may lack a cover added since.
    pub fn keep(
        &mut self,
        id: u64,
        draft: Option<String>,
        pressed: Result<Final, Refused>,
    ) -> Result<(), String> {
        if self.item(id)?.draft != draft {
            return Err(CHANGED.into());
        }
        self.finish(id, draft, pressed).map(drop)
    }

    /// A copy with the marks of `edition` left the app, whatever becomes of
    /// the capture.
    pub fn left(&mut self, id: u64, edition: Edition, export: Export) {
        let Ok(item) = self.item(id) else { return };
        match export {
            Export::Clipboard => {
                item.exports.clipboard = true;
                let saved = item.saved == Some(edition);
                self.only_copied = (!saved).then_some((id, edition));
            }
            Export::File(path) => {
                item.exports.files.push(path);
                item.saved = Some(edition);
                self.only_copied.take_if(|copy| *copy == (id, edition));
            }
        }
    }

    /// Everything asked for was done, so losing it now loses nothing, unless
    /// marks were added since `edition`.
    pub fn settle(&mut self, id: u64, edition: Edition, now: u64) {
        let Ok(item) = self.item(id) else { return };
        if item.edition() == edition {
            item.settled = Some(now);
        }
    }

    /// It was copied or saved with the marks of `edition`.
    pub fn exported(&mut self, id: u64, edition: Edition, export: Export, now: u64) {
        self.left(id, edition, export);
        self.settle(id, edition, now);
    }

    /// The editor closed. An untouched capture that nobody ever kept was let
    /// go, so it may make way for others, but it can still be picked up again.
    pub fn close(&mut self, id: u64, keep: bool, now: u64) {
        if self.open == Some(id) {
            self.open = None;
        }
        if let Ok(item) = self.item(id) {
            item.kept |= keep;
            if !item.kept && item.draft.is_none() && item.settled.is_none() {
                item.settled = Some(now);
            }
        }
    }

    pub fn toggle_pin(&mut self, id: u64) -> Result<(), String> {
        let item = self.item(id)?;
        item.pinned = !item.pinned;
        self.work += 1;
        Ok(())
    }

    pub fn remove(&mut self, id: u64) -> Result<(), String> {
        self.get(id).ok_or(GONE)?;
        if self.open == Some(id) {
            return Err("This capture is open in the editor. Close it there first.".into());
        }
        self.items.retain(|item| item.id != id);
        Ok(())
    }

    /// Everything except the capture in the editor.
    pub fn clear(&mut self) {
        let open = self.open;
        self.items.retain(|item| Some(item.id) == open);
    }

    /// Whether anything left.
    pub fn expire(&mut self, now: u64) -> bool {
        let before = self.items.len();
        let open = self.open;
        self.items.retain(|item| {
            Some(item.id) == open || item.leaves().is_none_or(|leaves| leaves > now)
        });
        self.items.len() < before
    }

    /// The editor is gone, however it went.
    pub fn release(&mut self) {
        self.open = None;
    }

    fn item(&mut self, id: u64) -> Result<&mut Item, String> {
        self.items
            .iter_mut()
            .find(|item| item.id == id)
            .ok_or_else(|| GONE.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::picture::press;
    use crate::picture::tests::{COVERED, covered};

    const NOW: u64 = 1_800_000_000_000;

    fn ids(shelf: &Shelf) -> Vec<u64> {
        shelf.items().map(|item| item.id).collect()
    }

    /// Taken, copied and closed again.
    fn used(shelf: &mut Shelf, now: u64) -> u64 {
        let id = shelf.add(vec![1], now);
        export(shelf, id, Export::Clipboard, now);
        shelf.close(id, false, now);
        id
    }

    fn unused(shelf: &mut Shelf, now: u64) -> u64 {
        let id = shelf.add(vec![1], now);
        shelf.close(id, true, now);
        id
    }

    /// Copied or saved as it is now.
    fn export(shelf: &mut Shelf, id: u64, export: Export, now: u64) {
        let edition = shelf.get(id).unwrap().edition();
        shelf.exported(id, edition, export, now);
    }

    fn draw(shelf: &mut Shelf, id: u64) {
        let pressed = press(covered(), (12, 8), Some(COVERED));
        shelf.finish(id, Some(COVERED.into()), pressed).unwrap();
    }

    #[test]
    fn three_captures_in_a_row_all_keep_their_marks() {
        let mut shelf = Shelf::default();
        let first = shelf.add(vec![1], NOW);
        shelf.mark(first, Some("one".into())).unwrap();
        let second = shelf.add(vec![1], NOW);
        shelf.mark(second, Some("two".into())).unwrap();
        let third = shelf.add(vec![1], NOW);
        assert_eq!(ids(&shelf), [third, second, first]);
        assert_eq!(shelf.current().unwrap().id, third);
        shelf.open(first).unwrap();
        assert_eq!(shelf.current().unwrap().draft.as_deref(), Some("one"));
        assert_eq!(shelf.get(second).unwrap().draft.as_deref(), Some("two"));
        assert!(shelf.get(third).unwrap().draft.is_none());
    }

    #[test]
    fn identical_pixels_are_still_two_captures() {
        let mut shelf = Shelf::default();
        let first = shelf.add(vec![1], NOW);
        let second = shelf.add(vec![1], NOW);
        assert_ne!(first, second);
        shelf.remove(first).unwrap();
        assert_eq!(shelf.mark(first, Some("late".into())), Err(GONE.into()));
        assert!(shelf.get(second).unwrap().draft.is_none());
    }

    #[test]
    fn a_full_shelf_gives_up_the_oldest_used_capture_and_never_unused_work() {
        let mut shelf = Shelf::default();
        let work = unused(&mut shelf, NOW);
        let later = used(&mut shelf, NOW + 20);
        let sooner = used(&mut shelf, NOW + 10);
        let pinned = used(&mut shelf, NOW);
        shelf.toggle_pin(pinned).unwrap();
        while shelf.items.len() < LIMIT {
            unused(&mut shelf, NOW);
        }
        assert!(shelf.has_room(NOW + 30));
        shelf.add(vec![1], NOW + 30);
        assert!(shelf.get(sooner).is_none());
        for id in [work, later, pinned] {
            assert!(shelf.get(id).is_some());
        }
        assert_eq!(shelf.items.len(), LIMIT);
    }

    #[test]
    fn a_shelf_full_of_unused_work_refuses_before_anything_is_lost() {
        let mut shelf = Shelf::default();
        let taken: Vec<_> = (0..LIMIT).map(|_| unused(&mut shelf, NOW)).collect();
        assert!(!shelf.has_room(NOW + KEEP_MS * 2), "unused work never ages");
        assert_eq!(shelf.items.len(), LIMIT);
        export(&mut shelf, taken[4], Export::Clipboard, NOW);
        assert!(shelf.has_room(NOW));
        // Something that slipped in anyway is kept as well.
        shelf.mark(taken[4], Some("more".into())).unwrap();
        let extra = shelf.add(vec![1], NOW);
        assert_eq!(shelf.items.len(), LIMIT + 1);
        assert!(shelf.get(extra).is_some());
    }

    #[test]
    fn two_files_opened_at_once_do_not_share_the_last_place() {
        let mut shelf = Shelf::default();
        for _ in 1..LIMIT {
            unused(&mut shelf, NOW);
        }
        assert!(shelf.add_if_room(vec![1], NOW).is_some());
        assert!(shelf.add_if_room(vec![1], NOW).is_none());
        assert_eq!(shelf.items.len(), LIMIT);
    }

    #[test]
    fn the_limit_counts_bytes_as_well() {
        let mut shelf = Shelf::default();
        let big = shelf.add(vec![0; MAX_BYTES], NOW);
        shelf.close(big, true, NOW);
        assert!(!shelf.has_room(NOW));
        export(&mut shelf, big, Export::Clipboard, NOW);
        assert!(shelf.has_room(NOW));
        let next = shelf.add(vec![1], NOW);
        assert_eq!(ids(&shelf), [next]);
    }

    #[test]
    fn a_used_capture_leaves_after_eight_hours_unless_pinned_or_open() {
        let mut shelf = Shelf::default();
        let gone = used(&mut shelf, NOW);
        let pinned = used(&mut shelf, NOW);
        shelf.toggle_pin(pinned).unwrap();
        let work = unused(&mut shelf, NOW);
        let open = used(&mut shelf, NOW);
        shelf.open(open).unwrap();
        shelf.expire(NOW + KEEP_MS - 1);
        assert_eq!(ids(&shelf), [open, work, pinned, gone]);
        shelf.expire(NOW + KEEP_MS);
        assert_eq!(ids(&shelf), [open, work, pinned]);
    }

    #[test]
    fn closing_lets_an_untouched_capture_go_but_never_a_marked_one() {
        let mut shelf = Shelf::default();
        let untouched = shelf.add(vec![1], NOW);
        shelf.close(untouched, false, NOW);
        assert!(shelf.get(untouched).unwrap().used());
        let kept = shelf.add(vec![1], NOW);
        shelf.close(kept, true, NOW);
        assert!(!shelf.get(kept).unwrap().used());
        let marked = shelf.add(vec![1], NOW);
        shelf.mark(marked, Some("arrow".into())).unwrap();
        shelf.close(marked, false, NOW);
        assert!(!shelf.get(marked).unwrap().used());
        assert_eq!(ids(&shelf), [marked, kept, untouched]);
    }

    #[test]
    fn a_kept_capture_is_not_let_go_by_closing_it_again() {
        let mut shelf = Shelf::default();
        let kept = unused(&mut shelf, NOW);
        // Settings, the Dock and Edit on the shelf all open it again.
        shelf.open(kept).unwrap();
        shelf.close(kept, false, NOW);
        assert!(!shelf.get(kept).unwrap().used());
        assert!(shelf.at_risk(false).is_some(), "quitting still warns");
        shelf.expire(NOW + KEEP_MS * 2);
        while shelf.has_room(NOW) {
            unused(&mut shelf, NOW);
        }
        assert_eq!(shelf.items.len(), LIMIT);
        assert!(shelf.get(kept).is_some());

        export(&mut shelf, kept, Export::Clipboard, NOW);
        assert!(shelf.get(kept).unwrap().used(), "copying it still counts");
        assert!(shelf.has_room(NOW));
    }

    /// The editor sends the picture behind the next capture. By then somebody
    /// may have opened this one again and covered something.
    #[test]
    fn a_late_picture_never_brings_back_older_marks() {
        let mut shelf = Shelf::default();
        let id = shelf.add(vec![1], NOW);
        let uncovered = || Ok(Final::fixture(b"uncovered"));
        shelf.mark(id, Some("arrow".into())).unwrap();
        shelf.mark(id, Some(COVERED.into())).unwrap();
        assert!(shelf.keep(id, Some("arrow".into()), uncovered()).is_err());
        let item = shelf.get(id).unwrap();
        assert_eq!(item.draft.as_deref(), Some(COVERED));
        assert!(item.finished().is_none());

        draw(&mut shelf, id);
        for late in [Some("arrow".into()), None] {
            assert!(shelf.keep(id, late, uncovered()).is_err());
            let item = shelf.get(id).unwrap();
            assert_eq!(item.finished().unwrap().png(), covered());
        }
    }

    #[test]
    fn a_picture_for_the_marks_as_they_are_is_kept() {
        let mut shelf = Shelf::default();
        let id = shelf.add(vec![1], NOW);
        shelf.mark(id, Some(COVERED.into())).unwrap();
        let pressed = press(covered(), (12, 8), Some(COVERED));
        shelf.keep(id, Some(COVERED.into()), pressed).unwrap();
        assert_eq!(shelf.get(id).unwrap().finished().unwrap().png(), covered());
    }

    #[test]
    fn marks_added_while_a_copy_is_made_are_still_work() {
        let mut shelf = Shelf::default();
        let id = shelf.add(vec![1], NOW);
        for marks in ["arrow", "arrow and cover"] {
            let copying = shelf.get(id).unwrap().edition();
            shelf.mark(id, Some(marks.into())).unwrap();
            shelf.exported(id, copying, Export::Clipboard, NOW);
            let item = shelf.get(id).unwrap();
            assert!(!item.used(), "the copy has no {marks}");
            assert!(item.exports.clipboard, "but it did leave");
            assert!(shelf.at_risk(false).is_some());
        }
        export(&mut shelf, id, Export::Clipboard, NOW);
        assert_eq!(shelf.at_risk(false), None);
    }

    #[test]
    fn marks_added_after_copying_are_work_again() {
        let mut shelf = Shelf::default();
        let id = shelf.add(vec![1], NOW);
        assert!(shelf.at_risk(false).is_some());
        export(&mut shelf, id, Export::Clipboard, NOW);
        assert_eq!(shelf.at_risk(false), None);
        shelf.mark(id, Some("arrow".into())).unwrap();
        assert!(shelf.at_risk(false).is_some());
        export(&mut shelf, id, Export::Clipboard, NOW);
        shelf.mark(id, Some("arrow".into())).unwrap();
        assert_eq!(shelf.at_risk(false), None, "nothing changed since");
        shelf.toggle_pin(id).unwrap();
        assert!(shelf.at_risk(false).is_some(), "somebody asked to keep it");
    }

    #[test]
    fn a_copy_this_process_still_serves_is_lost_with_it_unless_it_was_saved() {
        let mut shelf = Shelf::default();
        let file = || Export::File("/captures/one.png".into());
        let id = shelf.add(vec![1], NOW);
        export(&mut shelf, id, Export::Clipboard, NOW);
        assert_eq!(shelf.at_risk(false), None);
        assert!(shelf.at_risk(true).is_some());
        assert!(shelf.has_room(NOW), "it still makes way for others");
        export(&mut shelf, id, file(), NOW);
        assert_eq!(shelf.at_risk(true), None);

        shelf.mark(id, Some("arrow".into())).unwrap();
        export(&mut shelf, id, Export::Clipboard, NOW);
        assert!(shelf.at_risk(true).is_some(), "the file has no arrow");

        let next = shelf.add(vec![1], NOW);
        export(&mut shelf, next, file(), NOW);
        export(&mut shelf, next, Export::Clipboard, NOW);
        assert_eq!(shelf.at_risk(true), None, "the first copy was replaced");
    }

    /// The clipboard still holds it when the shelf no longer does.
    #[test]
    fn a_copy_this_process_still_serves_can_outlast_its_capture() {
        type Leave = fn(&mut Shelf, u64);
        let leaves: [Leave; 4] = [
            |shelf, id| shelf.remove(id).unwrap(),
            |shelf, _| shelf.clear(),
            |shelf, _| assert!(shelf.expire(NOW + KEEP_MS)),
            |shelf, id| {
                while shelf.get(id).is_some() {
                    let next = shelf.add(vec![1], NOW);
                    export(shelf, next, Export::File("/captures/next.png".into()), NOW);
                    shelf.close(next, false, NOW + 1);
                }
            },
        ];
        for leave in leaves {
            let mut shelf = Shelf::default();
            let id = used(&mut shelf, NOW);
            leave(&mut shelf, id);
            assert!(shelf.get(id).is_none());
            assert!(shelf.at_risk(true).is_some());
            assert_eq!(shelf.at_risk(false), None);
        }
    }

    #[test]
    fn a_file_with_other_marks_does_not_replace_what_was_copied() {
        let mut shelf = Shelf::default();
        let id = used(&mut shelf, NOW);
        shelf.mark(id, Some("arrow".into())).unwrap();
        export(
            &mut shelf,
            id,
            Export::File("/captures/one.png".into()),
            NOW,
        );
        assert!(shelf.at_risk(true).is_some(), "the copy has no arrow");
        assert_eq!(shelf.at_risk(false), None);
    }

    #[test]
    fn the_risk_changes_only_when_there_is_more_to_lose() {
        let mut shelf = Shelf::default();
        assert_eq!(shelf.at_risk(false), None);
        let first = unused(&mut shelf, NOW);
        unused(&mut shelf, NOW);
        let agreed = shelf.at_risk(false);
        export(&mut shelf, first, Export::Clipboard, NOW);
        shelf.remove(first).unwrap();
        assert_eq!(shelf.at_risk(false), agreed);
        unused(&mut shelf, NOW);
        assert_ne!(shelf.at_risk(false), agreed);
    }

    #[test]
    fn a_marked_capture_hands_out_its_checked_picture_and_never_the_original() {
        let mut shelf = Shelf::default();
        let id = shelf.add(vec![1], NOW);
        assert_eq!(shelf.get(id).unwrap().finished().unwrap().png(), [1]);
        shelf.mark(id, Some(COVERED.into())).unwrap();
        assert!(shelf.get(id).unwrap().finished().is_none());

        let refused = shelf.finish(id, Some(COVERED.into()), Err(Refused::Uncovered));
        assert!(refused.is_err());
        let item = shelf.get(id).unwrap();
        assert!(item.finished().is_none());
        assert_eq!(item.draft.as_deref(), Some(COVERED), "the marks stay");

        draw(&mut shelf, id);
        assert_eq!(
            shelf.get(id).unwrap().finished().unwrap().png(),
            covered(),
            "with the cover in it"
        );
        shelf.mark(id, Some("changed".into())).unwrap();
        assert!(
            shelf.get(id).unwrap().finished().is_none(),
            "the old picture no longer matches the marks"
        );
    }

    #[test]
    fn what_already_left_is_remembered_with_the_capture() {
        let mut shelf = Shelf::default();
        let id = shelf.add(vec![1], NOW);
        export(
            &mut shelf,
            id,
            Export::File("/captures/one.png".into()),
            NOW,
        );
        export(&mut shelf, id, Export::Clipboard, NOW);
        draw(&mut shelf, id);
        let exports = &shelf.get(id).unwrap().exports;
        assert!(exports.clipboard);
        assert_eq!(exports.files, ["/captures/one.png"]);
    }

    #[test]
    fn the_capture_in_the_editor_cannot_be_removed_under_it() {
        let mut shelf = Shelf::default();
        let other = unused(&mut shelf, NOW);
        let open = shelf.add(vec![1], NOW);
        assert!(shelf.remove(open).is_err());
        shelf.clear();
        assert_eq!(ids(&shelf), [open]);
        assert!(shelf.get(other).is_none());
        shelf.close(open, true, NOW);
        shelf.remove(open).unwrap();
        assert!(shelf.current().is_none());
    }
}
