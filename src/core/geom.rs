//! 座標と、浮動小数点の誤差を考慮した比較。

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

impl Point {
    pub const fn new(x: f64, y: f64) -> Self {
        Self { x, y }
    }
}

impl std::ops::Add for Point {
    type Output = Self;
    fn add(self, rhs: Self) -> Self {
        Self::new(self.x + rhs.x, self.y + rhs.y)
    }
}

impl std::ops::Sub for Point {
    type Output = Self;
    fn sub(self, rhs: Self) -> Self {
        Self::new(self.x - rhs.x, self.y - rhs.y)
    }
}

impl std::ops::Neg for Point {
    type Output = Self;
    fn neg(self) -> Self {
        Self::new(-self.x, -self.y)
    }
}

/// 誤差(イプシロン)を許容した等価比較。
pub fn real_equal(a: f64, b: f64) -> bool {
    (a - b).abs() <= f64::EPSILON
}

/// 誤差(イプシロン)を許容した範囲判定(両端を含む)。
pub fn real_in_range(value: f64, min: f64, max: f64) -> bool {
    min - f64::EPSILON <= value && value <= max + f64::EPSILON
}

/// 範囲の両端の大小を問わないclamp。NaNはそのまま返す。
pub fn clamp(value: f64, bound1: f64, bound2: f64) -> f64 {
    let (min, max) = if bound2 < bound1 {
        (bound2, bound1)
    } else {
        (bound1, bound2)
    };
    if value < min {
        min
    } else if max < value {
        max
    } else {
        value
    }
}

/// 線形補間。両端で誤差が出ないよう、`t == 1`では必ず`b`を返す。
pub fn lerp(a: f64, b: f64, t: f64) -> f64 {
    if t == 1. { b } else { a + t * (b - a) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clamp_accepts_swapped_bounds() {
        assert_eq!(clamp(5., 1., 0.), 1.);
        assert_eq!(clamp(-5., 1., 0.), 0.);
        assert_eq!(clamp(0.5, 1., 0.), 0.5);
        assert!(clamp(f64::NAN, 0., 1.).is_nan());
    }

    #[test]
    fn lerp_is_exact_at_the_end() {
        assert_eq!(lerp(0.1, 0.7, 1.), 0.7);
        assert_eq!(lerp(0.1, 0.7, 0.), 0.1);
    }
}
