//! A power with the same last bit on every system. `f64::powi` uses the C library's `pow` on
//! Windows and repeated multiplication elsewhere, and where a result is cut to a whole number,
//! such as the tries for the next skill level, the two can differ by one.

/// `base` to the power of `exponent`, multiplied in the order of compiler-rt's `__powidf2`.
pub fn powi(mut base: f64, exponent: i32) -> f64 {
    let mut left = exponent.unsigned_abs();
    let mut result = 1.0;
    while left > 0 {
        if left & 1 == 1 {
            result *= base;
        }
        left >>= 1;
        if left > 0 {
            base *= base;
        }
    }
    if exponent < 0 { 1.0 / result } else { result }
}

#[cfg(test)]
mod tests {
    use super::powi;

    /// Linux has always had these numbers.
    #[cfg(target_os = "linux")]
    #[test]
    fn same_as_linux() {
        for thousandths in (920..=4000).step_by(5) {
            let base = std::hint::black_box(f64::from(thousandths) / 1000.0);
            for exponent in -20..=200 {
                let exponent = std::hint::black_box(exponent);
                assert_eq!(
                    powi(base, exponent).to_bits(),
                    base.powi(exponent).to_bits(),
                    "{base} ^ {exponent}"
                );
            }
        }
    }

    #[test]
    fn third_skill_step() {
        assert_eq!((100.0 * ((powi(1.2, 3) - 1.0) / (1.2 - 1.0))) as i32, 364);
    }
}
