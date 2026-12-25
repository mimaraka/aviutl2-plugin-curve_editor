//! 複数の区間からなる「標準」カーブ。

use serde_json::{Value, json};

use super::base::GraphBase;
use super::bezier::Bezier;
use super::handle::DEFAULT_HANDLE_RATIO;
use super::segment::{
    HandleSide, MoveContext, Segment, Shape, move_handle, neighbor, place_anchor, set_handle,
};
use super::velocity;
use crate::core::geom::{Point, lerp, real_equal};
use crate::core::id::CurveId;
use crate::core::json::get_str;
use crate::core::strings::Strings;
use crate::core::types::SegmentType;

/// アンカーを追加したときのハンドルの長さ(画面上のピクセル数)。
const NEW_HANDLE_LENGTH: f64 = 50.;

#[derive(Debug)]
pub struct NormalCurve {
    pub base: GraphBase,
    /// 必ず1つ以上あり、(0, 0)から(1, 1)までを隙間なくつなぐ。
    segments: Vec<Segment>,
}

impl Default for NormalCurve {
    fn default() -> Self {
        Self {
            base: GraphBase::unit(true),
            segments: vec![default_segment()],
        }
    }
}

fn default_segment() -> Segment {
    Segment::with_type(GraphBase::unit(false), SegmentType::Bezier)
}

impl NormalCurve {
    pub fn segments(&self) -> &[Segment] {
        &self.segments
    }

    pub fn segments_mut(&mut self) -> &mut [Segment] {
        &mut self.segments
    }

    pub fn position(&self, id: CurveId) -> Option<usize> {
        self.segments.iter().position(|segment| segment.id() == id)
    }

    pub fn duplicate(&self) -> Self {
        Self {
            base: self.base.duplicate(),
            segments: self.segments.iter().map(Segment::duplicate).collect(),
        }
    }

    /// IDを維持したまま、内容だけを`other`で置き換える。
    pub fn assign(&mut self, other: &Self) {
        self.base.assign(&other.base);
        self.segments = other.segments.iter().map(Segment::duplicate).collect();
    }

    pub fn set_locked(&mut self, locked: bool) {
        self.base.locked = locked;
        for segment in &mut self.segments {
            segment.base.locked = locked;
        }
    }

    pub fn value(&self, progress: f64, start: f64, end: f64) -> f64 {
        self.base
            .modified(progress, start, end, &|p, s, e| self.segment_value(p, s, e))
    }

    fn segment_value(&self, progress: f64, start: f64, end: f64) -> f64 {
        let (Some(first), Some(last)) = (self.segments.first(), self.segments.last()) else {
            return start;
        };
        if progress < first.base.start.x {
            return start;
        }
        if last.base.end.x < progress {
            return end;
        }
        for (index, segment) in self.segments.iter().enumerate() {
            if segment.base.start.x <= progress && progress <= segment.base.end.x {
                return segment.value(progress, start, end);
            }
            // 区間の間に隙間があれば直線でつなぐ
            if let Some(next) = self.segments.get(index + 1)
                && segment.base.end.x < progress
                && progress < next.base.start.x
            {
                let (from, to) = (segment.base.end, next.base.start);
                let ratio = (progress - from.x) / (to.x - from.x);
                return start + (end - start) * lerp(from.y, to.y, ratio);
            }
        }
        start
    }

    pub fn clear(&mut self) {
        self.segments = vec![default_segment()];
    }

    pub fn is_default(&self) -> bool {
        match self.segments.as_slice() {
            [segment] => matches!(segment.shape, Shape::Bezier(_)) && segment.is_default(),
            _ => false,
        }
    }

    pub fn reverse(&mut self) {
        if self.base.locked {
            return;
        }
        self.segments.reverse();
        for segment in &mut self.segments {
            segment.reverse(false);
        }
    }

    pub fn reverse_segment(&mut self, id: CurveId) {
        if let Some(index) = self.position(id) {
            self.segments[index].reverse(true);
        }
    }

    /// `point`にアンカーを追加し、その位置の区間を2つに分ける。
    pub fn add_anchor(&mut self, point: Point, scale_x: f64) -> bool {
        if self.base.locked {
            return false;
        }
        let Some(index) = self
            .segments
            .iter()
            .position(|segment| segment.base.start.x < point.x && point.x < segment.base.end.x)
        else {
            return false;
        };
        let end = self.segments[index].base.end;
        let ratio = DEFAULT_HANDLE_RATIO;
        let left = Point::new((end.x - point.x) * ratio, (end.y - point.y) * ratio);
        let mut added = Segment::new(
            GraphBase::new(point, end, false),
            Shape::Bezier(Bezier::new(left, -left)),
        );
        place_anchor(&mut self.segments, index, HandleSide::Right, point);

        // 分けた区間がベジェなら、両端のハンドルを引き継ぐ
        let split = &mut self.segments[index];
        if let Some(right) = split.handle(HandleSide::Right) {
            let offset = right - split.base.end;
            set_handle(&mut added, HandleSide::Right, end + offset, true, None);
            let length = NEW_HANDLE_LENGTH / scale_x;
            for (segment, side, x) in [
                (&mut added, HandleSide::Left, point.x + length),
                (&mut *split, HandleSide::Right, point.x - length),
            ] {
                set_handle(segment, side, Point::new(x, point.y), true, None);
            }
            if let Some(left) = split.handle(HandleSide::Left) {
                set_handle(split, HandleSide::Left, left, true, None);
            }
        }
        self.segments.insert(index + 1, added);
        true
    }

    /// 区間を削除し、1つ前の区間を伸ばす。先頭の区間は削除できない。
    pub fn remove_segment(&mut self, id: CurveId) -> bool {
        if self.base.locked {
            return false;
        }
        let Some(index) = self.position(id).filter(|index| *index != 0) else {
            return false;
        };
        let end = self.segments[index].base.end;
        let handle = self.segments[index].handle(HandleSide::Right);
        place_anchor(&mut self.segments, index - 1, HandleSide::Right, end);
        if let Some(handle) = handle {
            let previous = &mut self.segments[index - 1];
            set_handle(previous, HandleSide::Right, handle, true, None);
        }
        self.segments.remove(index);
        true
    }

    /// 区間の種類を変える。
    pub fn replace_segment(&mut self, id: CurveId, segment_type: SegmentType) -> bool {
        if self.base.locked {
            return false;
        }
        let Some(index) = self.position(id) else {
            return false;
        };
        let base = &self.segments[index].base;
        let base = GraphBase::new(base.start, base.end, false);
        self.segments[index] = Segment::with_type(base, segment_type);
        true
    }

    /// 区間のハンドルの角度を、隣の区間の傾きに合わせる。
    pub fn match_handle_angle(
        &mut self,
        index: usize,
        side: HandleSide,
        scale: Point,
        ctx: MoveContext,
    ) {
        let Some(neighbor) = neighbor(&self.segments, index, side) else {
            return;
        };
        let segment = &self.segments[index];
        let Some(handle) = segment.handle(side) else {
            return;
        };
        let next_to = &self.segments[neighbor];
        let value = |progress| next_to.value(progress, 0., 1.);
        let pos = match side {
            HandleSide::Left => {
                let slope = velocity(value, next_to.base.end.x);
                let origin = segment.base.start;
                origin + rotate_to_slope(handle - origin, slope, scale)
            }
            HandleSide::Right => {
                let slope = velocity(value, next_to.base.start.x + 0.000001);
                let origin = segment.base.end;
                origin - rotate_to_slope(handle - origin, slope, scale)
            }
        };
        move_handle(&mut self.segments, index, side, pos, false, ctx);
    }

    pub fn to_json(&self) -> Value {
        let mut data = self.base.to_json("normal");
        data["segments"] = json!(
            self.segments
                .iter()
                .map(Segment::to_json)
                .collect::<Vec<_>>()
        );
        data
    }

    pub fn from_json(data: &Value, strings: &Strings) -> Option<Self> {
        if get_str(data, "type")? != "normal" {
            return None;
        }
        let base = GraphBase::from_json(data, true, strings)?;
        let segments: Vec<Segment> = data
            .get("segments")?
            .as_array()?
            .iter()
            .map(|segment| Segment::from_json(segment, strings))
            .collect::<Option<_>>()?;
        // (0, 0)から(1, 1)まで連続していることを確かめる
        let mut position = Point::new(0., 0.);
        for segment in &segments {
            if !is_same_point(segment.base.start, position) {
                return None;
            }
            position = segment.base.end;
        }
        if segments.is_empty() || !is_same_point(position, Point::new(1., 1.)) {
            return None;
        }
        Some(Self { base, segments })
    }
}

fn is_same_point(a: Point, b: Point) -> bool {
    real_equal(a.x, b.x) && real_equal(a.y, b.y)
}

/// 見た目の長さを保ったまま、ベクトルの向きを傾き`slope`に合わせる。
fn rotate_to_slope(offset: Point, slope: f64, scale: Point) -> Point {
    let angle = (offset.y * scale.y).atan2(offset.x * scale.x);
    let new_angle = (slope * scale.y / scale.x).atan();
    let (sin, cos) = (new_angle - angle).sin_cos();
    Point::new(
        cos * offset.x - sin * offset.y * scale.y / scale.x,
        sin * offset.x * scale.x / scale.y + cos * offset.y,
    )
}
