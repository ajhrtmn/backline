//! A row of controls that folds to fit: the least important ones move into
//! a menu when there's no room, so a bar stays on one line at any width.

/// Which controls fit in `space`. `widths` are in drawing order with `gap`
/// between them; those with the lowest `priority` go first (the later of
/// two equals), and once any goes there's a menu `more` wide to fit too.
pub fn fitting(widths: &[f32], priority: &[u8], gap: f32, more: f32, space: f32) -> Vec<bool> {
    let mut shown = vec![true; widths.len()];
    let mut total: f32 = widths.iter().map(|w| w + gap).sum();
    if total <= space {
        return shown;
    }
    total += more;
    while total > space {
        let Some(i) = (0..widths.len())
            .rev()
            .filter(|&i| shown[i])
            .min_by_key(|&i| priority.get(i).copied().unwrap_or(0))
        else {
            break;
        };
        shown[i] = false;
        total -= widths[i] + gap;
    }
    shown
}

#[cfg(test)]
mod tests {
    use super::fitting;

    #[test]
    fn the_least_important_go_first_and_only_as_many_as_needed() {
        let (w, p) = ([50.0; 4], [9, 1, 5, 9]);
        assert_eq!(fitting(&w, &p, 0.0, 20.0, 200.0), [true; 4]);
        assert_eq!(fitting(&w, &p, 0.0, 20.0, 190.0), [true, false, true, true]);
        assert_eq!(
            fitting(&w, &p, 0.0, 20.0, 130.0),
            [true, false, false, true]
        );
        assert_eq!(fitting(&w, &p, 0.0, 20.0, 1.0), [false; 4]);
        assert_eq!(fitting(&w, &p, 0.0, 20.0, -5.0), [false; 4]);
        assert!(fitting(&[], &[], 1.0, 1.0, 0.0).is_empty());
    }

    #[test]
    fn a_wider_window_never_shows_less() {
        let w = [80.0, 33.0, 120.0, 45.0, 60.0];
        let p = [3, 9, 1, 7, 3];
        let mut before = 0;
        for space in 0..500 {
            let n = fitting(&w, &p, 4.0, 50.0, space as f32)
                .iter()
                .filter(|s| **s)
                .count();
            assert!(n >= before, "at {space}");
            before = n;
        }
    }
}
