//! Where the segments of the menu bar go. Pure math.

/// `left` is placed from the left edge, `right` from the right edge (first item
/// outermost). The right side has priority; a segment that would collide is hidden.
pub fn place(
    width: f32,
    padding: f32,
    left: &[f32],
    right: &[f32],
) -> (Vec<Option<f32>>, Vec<Option<f32>>) {
    let mut edge = width - padding;
    let mut full = false;
    let right: Vec<Option<f32>> = right
        .iter()
        .map(|&w| {
            full |= edge - w < padding;
            (!full).then(|| {
                edge -= w;
                edge
            })
        })
        .collect();
    let mut at = padding;
    let mut full = false;
    let left = left
        .iter()
        .map(|&w| {
            // Once one does not fit, the later ones are hidden too: no gaps.
            full |= at + w > edge;
            (!full).then(|| {
                let x = at;
                at += w;
                x
            })
        })
        .collect();
    (left, right)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fills_from_both_ends() {
        let (left, right) = place(1000.0, 10.0, &[40.0, 100.0], &[60.0, 30.0]);
        assert_eq!(left, [Some(10.0), Some(50.0)]);
        assert_eq!(right, [Some(930.0), Some(900.0)]);
    }

    #[test]
    fn left_menus_give_way_without_leaving_gaps() {
        let (left, right) = place(300.0, 10.0, &[40.0, 100.0, 20.0], &[200.0]);
        assert_eq!(right, [Some(90.0)]);
        assert_eq!(left, [Some(10.0), None, None]);
    }

    #[test]
    fn right_items_that_do_not_fit_are_dropped_from_the_inside() {
        let (_, right) = place(100.0, 10.0, &[], &[50.0, 50.0, 5.0]);
        assert_eq!(right, [Some(40.0), None, None]);
    }
}
