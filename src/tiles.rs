//! One or two equal columns. Tiles next to each other get the same height.
use gtk::prelude::*;
use gtk::subclass::prelude::*;
use gtk::{Orientation, glib};

const GAP: i32 = 10;
/// Two columns from this width on.
const WIDE: i32 = 600;

fn shown(parent: &gtk::Widget) -> Vec<gtk::Widget> {
    std::iter::successors(parent.first_child(), |w| w.next_sibling()).filter(|w| w.should_layout()).collect()
}

/// Columns, and the width of each.
fn columns(width: i32) -> (usize, i32) {
    if width >= WIDE { (2, (width - GAP) / 2) } else { (1, width) }
}

fn height(row: &[gtk::Widget], width: i32) -> i32 {
    row.iter().map(|w| w.measure(Orientation::Vertical, width).1).max().unwrap_or(0)
}

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct Tiles;

    #[glib::object_subclass]
    impl ObjectSubclass for Tiles {
        const NAME: &'static str = "ZinadTiles";
        type Type = super::Tiles;
        type ParentType = gtk::LayoutManager;
    }

    impl ObjectImpl for Tiles {}

    impl LayoutManagerImpl for Tiles {
        fn request_mode(&self, _: &gtk::Widget) -> gtk::SizeRequestMode {
            gtk::SizeRequestMode::HeightForWidth
        }

        fn measure(&self, parent: &gtk::Widget, side: Orientation, size: i32) -> (i32, i32, i32, i32) {
            let tiles = shown(parent);
            let narrowest = || tiles.iter().map(|w| w.measure(Orientation::Horizontal, -1).0).max().unwrap_or(0);
            if side == Orientation::Horizontal {
                let min = narrowest();
                return (min, min.max(WIDE), -1, -1);
            }
            let (n, width) = columns(if size < 0 { narrowest().max(WIDE) } else { size });
            let rows = tiles.chunks(n);
            let gaps = GAP * (rows.len() as i32 - 1).max(0);
            let all = rows.map(|r| height(r, width)).sum::<i32>() + gaps;
            (all, all, -1, -1)
        }

        fn allocate(&self, parent: &gtk::Widget, width: i32, _: i32, _: i32) {
            let (n, each) = columns(width);
            let rtl = parent.direction() == gtk::TextDirection::Rtl;
            let mut y = 0;
            for row in shown(parent).chunks(n) {
                let tall = height(row, each);
                for (i, w) in row.iter().enumerate() {
                    let x = i as i32 * (each + GAP);
                    let x = if rtl { width - each - x } else { x };
                    w.size_allocate(&gtk::Allocation::new(x, y, each, tall), -1);
                }
                y += tall + GAP;
            }
        }
    }
}

glib::wrapper! {
    pub struct Tiles(ObjectSubclass<imp::Tiles>) @extends gtk::LayoutManager;
}

impl Tiles {
    pub fn new() -> Self {
        glib::Object::new()
    }
}
