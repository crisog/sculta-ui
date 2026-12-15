use scultui_core::{Fleet, Framing};

const EXPANDED_MARK: u32 = 1;
const TILE_MARK_BASE: u32 = 100;

/// Strongly typed mapping between Rune effect-slot marks and fleet viewports.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ViewSlot {
    Expanded,
    Tile(usize),
}

impl ViewSlot {
    pub fn to_mark(self) -> Option<u32> {
        match self {
            Self::Expanded => Some(EXPANDED_MARK),
            Self::Tile(idx) => u32::try_from(idx).ok()?.checked_add(TILE_MARK_BASE),
        }
    }

    pub fn from_mark(mark: u32) -> Option<Self> {
        if mark == EXPANDED_MARK {
            Some(Self::Expanded)
        } else if mark >= TILE_MARK_BASE {
            Some(Self::Tile((mark - TILE_MARK_BASE) as usize))
        } else {
            None
        }
    }

    pub fn resolve_agent_index(self, fleet: &Fleet) -> Option<usize> {
        match self {
            Self::Expanded => fleet.expanded.filter(|&idx| idx < fleet.agents.len()),
            Self::Tile(idx) => (idx < fleet.agents.len()).then_some(idx),
        }
    }

    pub fn framing(self) -> Framing {
        match self {
            Self::Expanded => Framing::Focus,
            Self::Tile(_) => Framing::Tile,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slot_marks_round_trip_without_collision() {
        let exp = ViewSlot::Expanded.to_mark().unwrap();
        assert_eq!(ViewSlot::from_mark(exp), Some(ViewSlot::Expanded));

        let max_tile_idx = (u32::MAX - TILE_MARK_BASE) as usize;
        for idx in [0, 1, 10, 900, 2000, max_tile_idx] {
            let slot = ViewSlot::Tile(idx);
            let mark = slot.to_mark().expect("valid tile index must encode");
            assert_ne!(mark, exp);
            assert_eq!(ViewSlot::from_mark(mark), Some(slot));
        }

        assert_eq!(ViewSlot::Tile(max_tile_idx + 1).to_mark(), None);
        assert_eq!(ViewSlot::Tile(usize::MAX).to_mark(), None);
        assert_eq!(ViewSlot::from_mark(0), None);
        assert_eq!(ViewSlot::from_mark(50), None);
    }
}
