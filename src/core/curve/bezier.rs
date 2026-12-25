//! ベジェカーブの計算と、コード(整数値)との相互変換。

use std::f64::consts::PI;

use super::base::GraphBase;
use super::handle::{Anchors, BezierHandle, DEFAULT_HANDLE_RATIO};
use crate::core::geom::{Point, clamp, real_equal, real_in_range};

#[derive(Debug)]
pub struct Bezier {
    pub left: BezierHandle,
    pub right: BezierHandle,
    /// アンカーの移動を始めたときのハンドルの位置。
    pub(super) saved_left: Point,
    pub(super) saved_right: Point,
}

impl Default for Bezier {
    fn default() -> Self {
        let ratio = DEFAULT_HANDLE_RATIO;
        Self::new(Point::new(ratio, ratio), Point::new(-ratio, -ratio))
    }
}

pub fn left_anchors(base: &GraphBase) -> Anchors {
    Anchors {
        origin: base.start,
        opposite: base.end,
    }
}

pub fn right_anchors(base: &GraphBase) -> Anchors {
    Anchors {
        origin: base.end,
        opposite: base.start,
    }
}

impl Bezier {
    pub fn new(left: Point, right: Point) -> Self {
        Self {
            left: BezierHandle::new(left),
            right: BezierHandle::new(right),
            saved_left: Point::default(),
            saved_right: Point::default(),
        }
    }

    pub fn duplicate(&self) -> Self {
        Self::new(self.left.pos(), self.right.pos())
    }

    pub fn clear(&mut self, base: &GraphBase) {
        self.left.clear(left_anchors(base));
        self.right.clear(right_anchors(base));
    }

    pub fn is_default(&self, base: &GraphBase) -> bool {
        self.left.is_default(left_anchors(base)) && self.right.is_default(right_anchors(base))
    }

    pub fn set_handles(&mut self, base: &GraphBase, left: Point, right: Point) {
        self.left.move_to(left_anchors(base), left, false, None);
        self.right.move_to(right_anchors(base), right, false, None);
    }

    pub fn reverse(&mut self, base: &GraphBase) {
        let (left, right) = (self.left.pos(), self.right.pos());
        self.set_handles(base, -right, -left);
    }

    pub fn value(&self, base: &GraphBase, progress: f64) -> f64 {
        let progress = clamp(progress, base.start.x, base.end.x);
        // 端点での誤差を避ける
        if real_equal(progress, 0.) {
            return base.start.y;
        }
        if real_equal(progress, 1.) {
            return base.end.y;
        }
        let p0 = base.start;
        let p1 = base.start + self.left.pos();
        let p2 = base.end + self.right.pos();
        let p3 = base.end;
        let t = solve_t(p0.x, p1.x, p2.x, p3.x, progress);
        (p3.y + 3. * (p1.y - p2.y) - p0.y) * t * t * t
            + (p2.y - 2. * p1.y + p0.y) * 3. * t * t
            + (p1.y - p0.y) * 3. * t
            + p0.y
    }

    /// 区間の幅・高さを1としたときの制御点`[x1, y1, x2, y2]`。
    ///
    /// 幅・高さが0の区間では、0除算を避けて端点の値にする。
    fn normalized(&self, base: &GraphBase) -> [f64; 4] {
        let (width, height) = (base.width(), base.height());
        let (left, right) = (self.left.pos(), self.right.pos());
        let (x1, x2) = if real_equal(width, 0.) {
            (0., 1.)
        } else {
            (left.x / width, 1. + right.x / width)
        };
        let (y1, y2) = if real_equal(height, 0.) {
            (0., 1.)
        } else {
            (left.y / height, 1. + right.y / height)
        };
        [x1, y1, x2, y2]
    }

    pub fn encode(&self, base: &GraphBase) -> i32 {
        const MIN_Y: f32 = -2.73;
        const MAX_Y: f32 = 3.73;
        let [x1, y1, x2, y2] = self.normalized(base);
        let round = |value: f32| (value * 100.).round() as i32;
        let round_y = |value: f64| round((value as f32).clamp(MIN_Y, MAX_Y));
        let (ix1, iy1) = (round(x1 as f32), round_y(y1));
        let (ix2, iy2) = (round(x2 as f32), round_y(y2));
        let code = 6600047_i32
            .wrapping_mul(iy2 + 273)
            .wrapping_add(65347 * ix2 + 101 * (iy1 + 273) + ix1)
            .wrapping_sub(i32::MAX);
        // -12368442~12368442はIDカーブが使うため避ける
        if code >= -12368442 {
            code.wrapping_add(24736885)
        } else {
            code
        }
    }

    /// コードからハンドルの位置(相対座標)を求める。
    ///
    /// | 範囲 | 用途 |
    /// |---|---|
    /// | -2147483647 ~ -12368443 | ベジェ |
    /// | -12368442 ~ -1, 1 ~ 12368442 | IDカーブ |
    /// | 12368443 ~ 2147483646 | ベジェ |
    pub fn decode(base: &GraphBase, code: i32) -> Option<(Point, Point)> {
        let number = if code <= -12368443 {
            i64::from(code) + i64::from(i32::MAX)
        } else if (12368443..i32::MAX).contains(&code) {
            i64::from(code) + 2122746762
        } else {
            return None;
        };
        let iy2 = number / 6600047;
        let ix2 = (number - iy2 * 6600047) / 65347;
        let rest = number - (iy2 * 6600047 + ix2 * 65347);
        let iy1 = rest / 101;
        let ix1 = rest % 101;
        let x1 = ix1 as f64 * 0.01;
        let y1 = (iy1 - 273) as f64 * 0.01;
        let x2 = ix2 as f64 * 0.01;
        let y2 = (iy2 - 273) as f64 * 0.01;
        Some(Self::denormalize(base, [x1, y1, x2, y2]))
    }

    pub fn params(&self, base: &GraphBase) -> Vec<f64> {
        self.normalized(base).to_vec()
    }

    pub fn from_params(base: &GraphBase, params: &[f64]) -> Option<(Point, Point)> {
        let params: [f64; 4] = params.try_into().ok()?;
        if !real_in_range(params[0], 0., 1.) || !real_in_range(params[2], 0., 1.) {
            return None;
        }
        Some(Self::denormalize(base, params))
    }

    fn denormalize(base: &GraphBase, [x1, y1, x2, y2]: [f64; 4]) -> (Point, Point) {
        let (width, height) = (base.width(), base.height());
        (
            Point::new(width * x1, height * y1),
            Point::new(width * (x2 - 1.), height * (y2 - 1.)),
        )
    }
}

/// X座標が`x`になる媒介変数tを、3次方程式を解いて求める。
fn solve_t(x0: f64, x1: f64, x2: f64, x3: f64, x: f64) -> f64 {
    let in_unit = |t: &f64| real_in_range(*t, 0., 1.);
    let cubic = x3 + 3. * (x1 - x2) - x0;
    let quadratic = x2 - 2. * x1 + x0;
    let linear = x1 - x0;
    let constant = x0 - x;

    if real_equal(cubic, 0.) {
        if real_equal(quadratic, 0.) {
            // 1次以下
            return if real_equal(linear, 0.) {
                0.
            } else {
                -constant / (3. * linear)
            };
        }
        // 2次
        let root = (9. * linear * linear - 12. * constant * quadratic).sqrt();
        return [
            (-3. * linear + root) / (6. * quadratic),
            (-3. * linear - root) / (6. * quadratic),
        ]
        .into_iter()
        .find(in_unit)
        .unwrap_or(0.);
    }

    // カルダノの公式
    let a0 = constant / cubic;
    let a1 = 3. * linear / cubic;
    let a2 = 3. * quadratic / cubic;
    let shift = a2 / 3.;
    let p = a1 - a2 * a2 / 3.;
    let q = a0 - a1 * a2 / 3. + a2 * a2 * a2 * 2. / 27.;
    let discriminant = q * q * 0.25 + p * p * p / 27.;

    if discriminant < 0. {
        // 相異なる3つの実数解
        let radius = (q * q * 0.25 - discriminant).powf(0.5 / 3.) * 2.;
        let theta = (-discriminant).sqrt().atan2(-q * 0.5) / 3.;
        [
            radius * theta.cos() - shift,
            radius * (theta + PI * 2. / 3.).cos() - shift,
            radius * (theta + PI * 4. / 3.).cos() - shift,
        ]
        .into_iter()
        .find(in_unit)
        .unwrap_or(0.)
    } else if real_equal(discriminant, 0.) {
        // 重解。qが正のときも実数の立方根をとる
        let root = (-q * 0.5).cbrt();
        [-root - shift, 2. * root - shift]
            .into_iter()
            .find(in_unit)
            .unwrap_or(0.)
    } else {
        // 1つの実数解
        let root = discriminant.sqrt();
        (-q * 0.5 + root).cbrt() + (-q * 0.5 - root).cbrt() - shift
    }
}
