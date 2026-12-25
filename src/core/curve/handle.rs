//! ベジェカーブのハンドル。
//!
//! 座標はアンカーからの相対位置で保持する。修飾キーによる拘束は次の通り。
//!
//! - Shift: 水平にスナップ
//! - Alt: 角度を固定
//! - Ctrl: 長さを固定
//! - Ctrl+Shift: 反対側のハンドルを対称に動かす(長さの固定とスナップは解除)

use std::f64::consts::FRAC_PI_2;

use crate::core::geom::{Point, clamp, real_equal};
use crate::core::keys::{KeyEdge, Modifiers};

pub const DEFAULT_HANDLE_RATIO: f64 = 0.3;

/// ハンドルの根元のアンカーと、その反対側のアンカー。
#[derive(Debug, Clone, Copy)]
pub struct Anchors {
    pub origin: Point,
    pub opposite: Point,
}

impl Anchors {
    fn span(self) -> Point {
        self.opposite - self.origin
    }

    fn default_handle(self) -> Point {
        let span = self.span();
        Point::new(span.x * DEFAULT_HANDLE_RATIO, span.y * DEFAULT_HANDLE_RATIO)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Snap {
    Origin,
    Opposite,
}

#[derive(Debug, Clone)]
pub struct BezierHandle {
    pos: Point,
    scale: Point,
    locked_tangent: Option<f64>,
    locked_length: Option<f64>,
    snap: Option<Snap>,
    key_snap: KeyEdge,
    key_tangent: KeyEdge,
    key_length: KeyEdge,
    key_symmetric: KeyEdge,
}

impl BezierHandle {
    pub fn new(pos: Point) -> Self {
        Self {
            pos,
            scale: Point::new(1., 1.),
            locked_tangent: None,
            locked_length: None,
            snap: None,
            key_snap: KeyEdge::default(),
            key_tangent: KeyEdge::default(),
            key_length: KeyEdge::default(),
            key_symmetric: KeyEdge::default(),
        }
    }

    /// アンカーからの相対座標。
    pub fn pos(&self) -> Point {
        self.pos
    }

    pub fn scale(&self) -> Point {
        self.scale
    }

    /// 移動中かどうかに関わる状態を持たない複製を作る。
    pub fn duplicate(&self) -> Self {
        Self::new(self.pos)
    }

    pub fn clear(&mut self, anchors: Anchors) {
        self.pos = anchors.default_handle();
    }

    pub fn is_default(&self, anchors: Anchors) -> bool {
        let default = anchors.default_handle();
        real_equal(self.pos.x, default.x) && real_equal(self.pos.y, default.y)
    }

    pub fn lock_length(&mut self) {
        self.locked_length = Some(self.scaled_length(self.pos));
    }

    pub fn lock_tangent(&mut self) {
        if self.pos.x != 0. {
            self.locked_tangent = Some(self.pos.y / self.pos.x);
        }
    }

    pub fn unlock_tangent(&mut self) {
        self.locked_tangent = None;
    }

    /// 対称移動のキーが押された瞬間か。
    pub fn symmetric_began(&self) -> bool {
        self.key_symmetric.is_down()
    }

    pub fn is_symmetric(&self) -> bool {
        self.key_symmetric.is_pressed()
    }

    /// 対称移動のキーが離された瞬間か。
    pub fn symmetric_ended(&self) -> bool {
        self.key_symmetric.is_up()
    }

    pub fn begin_move(&mut self, anchors: Anchors, scale: Point, keys: Modifiers) {
        self.scale = scale;
        self.release_constraints();
        self.update_keys(anchors, keys);
    }

    pub fn end_move(&mut self) {
        self.release_constraints();
    }

    /// 相対座標を指定して移動する。`keys`を渡すと、修飾キーによる拘束も更新する。
    pub fn move_to(
        &mut self,
        anchors: Anchors,
        pos: Point,
        keep_angle: bool,
        keys: Option<Modifiers>,
    ) {
        if let Some(keys) = keys {
            self.update_keys(anchors, keys);
        }
        let mut pos = limit_x(anchors, pos, keep_angle);
        if let Some(tangent) = self.locked_tangent {
            pos.y = pos.x * tangent;
        }
        if let Some(length) = self.locked_length {
            pos = self.with_length(anchors, pos, length);
        }
        match self.snap {
            Some(Snap::Origin) => pos.y = 0.,
            Some(Snap::Opposite) => pos.y = anchors.span().y,
            None => {}
        }
        if self.locked_length.is_some() {
            pos = limit_x(anchors, pos, true);
        }
        self.pos = pos;
    }

    fn release_constraints(&mut self) {
        self.locked_length = None;
        self.locked_tangent = None;
        self.snap = None;
    }

    fn scaled_length(&self, pos: Point) -> f64 {
        (pos.x * self.scale.x).hypot(pos.y * self.scale.y)
    }

    fn with_length(&self, anchors: Anchors, pos: Point, length: f64) -> Point {
        let current = self.scaled_length(pos);
        if current == 0. {
            let width = anchors.span().x;
            if width == 0. {
                return pos;
            }
            Point::new(length / self.scale.x * width.signum(), pos.y)
        } else {
            let ratio = length / current;
            Point::new(pos.x * ratio, pos.y * ratio)
        }
    }

    /// 近い方のアンカーの高さにスナップする。
    fn snap_to_nearest(&mut self, anchors: Anchors) {
        let to_origin = self.pos.y.abs();
        let to_opposite = (anchors.span().y - self.pos.y).abs();
        self.snap = Some(if to_origin < to_opposite {
            Snap::Origin
        } else {
            Snap::Opposite
        });
    }

    fn update_keys(&mut self, anchors: Anchors, keys: Modifiers) {
        self.key_snap.update(keys.shift);
        self.key_tangent.update(keys.alt);
        self.key_length.update(keys.ctrl);
        self.key_symmetric.update(keys.ctrl && keys.shift);

        if self.key_tangent.is_down() {
            self.lock_tangent();
        } else if self.key_tangent.is_up() {
            self.unlock_tangent();
        }
        if self.key_length.is_down() {
            self.lock_length();
        } else if self.key_length.is_up() {
            self.locked_length = None;
        }
        if self.key_snap.is_down() {
            self.snap_to_nearest(anchors);
        } else if self.key_snap.is_up() {
            self.snap = None;
        }

        // Ctrl+Shiftは単独のCtrl・Shiftより優先する
        if self.key_symmetric.is_down() {
            self.locked_length = None;
            self.snap = None;
        } else if self.key_symmetric.is_up() {
            if self.key_length.is_pressed() {
                self.lock_length();
            }
            if self.key_snap.is_pressed() {
                self.snap_to_nearest(anchors);
            }
        }
    }
}

/// X座標を2つのアンカーの間に収める。
fn limit_x(anchors: Anchors, pos: Point, keep_angle: bool) -> Point {
    let x = clamp(pos.x, 0., anchors.span().x);
    let mut y = pos.y;
    if keep_angle {
        let angle = pos.y.atan2(pos.x);
        if !real_equal(angle, FRAC_PI_2) && !real_equal(angle, -FRAC_PI_2) {
            y = x * angle.tan();
        }
    }
    Point::new(x, y)
}
