//! Pure A–B loop state machine.

pub const MIN_LOOP_GAP: f64 = 0.25;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum AbLoopState {
    #[default]
    Off,
    PointA(f64),
    Active {
        a: f64,
        b: f64,
    },
}

impl AbLoopState {
    pub fn toggle(self, pos: f64, duration: f64) -> Self {
        let p = if pos.is_finite() { pos.max(0.0) } else { 0.0 };
        let p = if duration.is_finite() && duration > 0.0 {
            p.min(duration)
        } else {
            p
        };
        match self {
            Self::Off => Self::PointA(p),
            Self::PointA(a) => {
                if p >= a + MIN_LOOP_GAP {
                    Self::Active { a, b: p }
                } else {
                    Self::Off
                }
            }
            Self::Active { .. } => Self::Off,
        }
    }

    pub fn active_range(self) -> Option<(f64, f64)> {
        match self {
            Self::Active { a, b } => Some((a, b)),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ab_loop_cycles_off_a_active_off() {
        let s = AbLoopState::Off.toggle(10.0, 120.0);
        assert_eq!(s, AbLoopState::PointA(10.0));
        assert_eq!(s.active_range(), None);

        let s = s.toggle(25.5, 120.0);
        assert_eq!(s, AbLoopState::Active { a: 10.0, b: 25.5 });
        assert_eq!(s.active_range(), Some((10.0, 25.5)));

        let s = s.toggle(15.0, 120.0);
        assert_eq!(s, AbLoopState::Off);
        assert_eq!(s.active_range(), None);
    }

    #[test]
    fn ab_loop_clears_if_b_is_not_after_a() {
        let s = AbLoopState::PointA(20.0).toggle(15.0, 120.0);
        assert_eq!(s, AbLoopState::Off);
        let s = AbLoopState::PointA(20.0).toggle(20.1, 120.0);
        assert_eq!(s, AbLoopState::Off);
    }
}
