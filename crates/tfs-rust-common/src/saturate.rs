//! Integer narrowing that clamps instead of wrapping.

/// Narrow `value` to `T`, clamping to `T`'s range.
///
/// Use it for numbers that come from outside the simulation (config, scripts), where an
/// out-of-range value should become the nearest allowed one. `value as T` would wrap:
/// `70_000_i64 as u16` is `4_464`, while `saturate::<_, u16>(70_000_i64)` is `65_535`.
///
/// Game arithmetic that must overflow the way the 7.72 server did keeps its `as` cast.
pub fn saturate<S, T: SaturateFrom<S>>(value: S) -> T {
    T::saturate_from(value)
}

/// Conversion used by [`saturate`].
pub trait SaturateFrom<S>: Sized {
    fn saturate_from(value: S) -> Self;
}

macro_rules! impl_saturate_from_signed {
    ($src:ty => $($dst:ty),+) => {$(
        impl SaturateFrom<$src> for $dst {
            fn saturate_from(value: $src) -> Self {
                Self::try_from(value).unwrap_or(if value < 0 { Self::MIN } else { Self::MAX })
            }
        }
    )+};
}

impl_saturate_from_signed!(i64 => i32, i16, i8, u64, u32, u16, u8);
impl_saturate_from_signed!(i32 => i16, i8, u64, u32, u16, u8);

#[cfg(test)]
mod tests {
    use super::saturate;

    #[test]
    fn clamps_to_the_target_range() {
        assert_eq!(saturate::<_, u16>(70_000_i64), u16::MAX);
        assert_eq!(saturate::<_, u16>(-1_i64), 0);
        assert_eq!(saturate::<_, i32>(i64::MAX), i32::MAX);
        assert_eq!(saturate::<_, i32>(i64::MIN), i32::MIN);
        assert_eq!(saturate::<_, u8>(-5_i32), 0);
        assert_eq!(saturate::<_, u64>(-5_i64), 0);
    }

    #[test]
    fn keeps_values_that_fit() {
        assert_eq!(saturate::<_, u16>(4_464_i64), 4_464);
        assert_eq!(saturate::<_, i32>(-7_i64), -7);
        assert_eq!(saturate::<_, u32>(2_000_i32), 2_000);
    }
}
