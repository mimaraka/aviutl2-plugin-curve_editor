//! グラフ上の1区間のカーブと、隣り合う区間の連動。
//!
//! 「標準」カーブは区間の並び(チェーン)で、アンカーやハンドルの移動が隣の区間に波及する。
//! 移動に関する操作は、チェーン全体と対象の添字を受け取る関数にしている。
//! 隣のないカーブ(ベジェ・振動・バウンスモードのカーブなど)は、長さ1のチェーンとして扱う。

use serde_json::Value;

use super::base::{GraphBase, point_from_json};
use super::bezier::{Bezier, left_anchors, right_anchors};
use super::bounce::Bounce;
use super::elastic::Elastic;
use crate::core::geom::{Point, clamp, real_in_range};
use crate::core::id::CurveId;
use crate::core::json::{get_bool, get_f64, get_str};
use crate::core::keys::Modifiers;
use crate::core::strings::{StringId, Strings};
use crate::core::types::{EditMode, SegmentType};

#[derive(Debug)]
pub enum Shape {
    Linear,
    Bezier(Bezier),
    Elastic(Elastic),
    Bounce(Bounce),
}

#[derive(Debug)]
pub struct Segment {
    pub base: GraphBase,
    pub shape: Shape,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HandleSide {
    Left,
    Right,
}

impl HandleSide {
    pub fn opposite(self) -> Self {
        match self {
            HandleSide::Left => HandleSide::Right,
            HandleSide::Right => HandleSide::Left,
        }
    }
}

/// ハンドルの移動に影響する、カーブの外側の状態。
#[derive(Debug, Clone, Copy, Default)]
pub struct MoveContext {
    pub keys: Modifiers,
    /// 隣り合うベジェのハンドルを一直線に揃えるか。
    pub align_handle: bool,
}

impl Segment {
    pub fn new(base: GraphBase, shape: Shape) -> Self {
        Self { base, shape }
    }

    /// `segment_type`の既定の形のセグメントを作る。
    pub fn with_type(base: GraphBase, segment_type: SegmentType) -> Self {
        let shape = match segment_type {
            SegmentType::Linear => Shape::Linear,
            SegmentType::Bezier => {
                let mut bezier = Bezier::default();
                bezier.clear(&base);
                Shape::Bezier(bezier)
            }
            SegmentType::Elastic => Shape::Elastic(Elastic::default()),
            SegmentType::Bounce => Shape::Bounce(Bounce::default()),
        };
        Self { base, shape }
    }

    pub fn id(&self) -> CurveId {
        self.base.id()
    }

    pub fn segment_type(&self) -> SegmentType {
        match self.shape {
            Shape::Linear => SegmentType::Linear,
            Shape::Bezier(_) => SegmentType::Bezier,
            Shape::Elastic(_) => SegmentType::Elastic,
            Shape::Bounce(_) => SegmentType::Bounce,
        }
    }

    pub fn name(&self) -> &'static str {
        match self.shape {
            Shape::Linear => "linear",
            Shape::Bezier(_) => "bezier",
            Shape::Elastic(_) => "elastic",
            Shape::Bounce(_) => "bounce",
        }
    }

    pub fn label(&self) -> StringId {
        match self.shape {
            Shape::Linear => StringId::CurveTypeLinear,
            Shape::Bezier(_) => StringId::CurveTypeBezier,
            Shape::Elastic(_) => StringId::CurveTypeElastic,
            Shape::Bounce(_) => StringId::CurveTypeBounce,
        }
    }

    /// このカーブを単独で編集するモード。直線には対応するモードがない。
    pub fn edit_mode(&self) -> Option<EditMode> {
        match self.shape {
            Shape::Linear => None,
            Shape::Bezier(_) => Some(EditMode::Bezier),
            Shape::Elastic(_) => Some(EditMode::Elastic),
            Shape::Bounce(_) => Some(EditMode::Bounce),
        }
    }

    pub fn duplicate(&self) -> Self {
        Self {
            base: self.base.duplicate(),
            shape: match &self.shape {
                Shape::Linear => Shape::Linear,
                Shape::Bezier(bezier) => Shape::Bezier(bezier.duplicate()),
                Shape::Elastic(elastic) => Shape::Elastic(*elastic),
                Shape::Bounce(bounce) => Shape::Bounce(*bounce),
            },
        }
    }

    pub fn value(&self, progress: f64, start: f64, end: f64) -> f64 {
        self.base.modified(progress, start, end, &|p, s, e| {
            let relative = match &self.shape {
                Shape::Linear => crate::core::geom::lerp(
                    self.base.start.y,
                    self.base.end.y,
                    self.base.relative_progress(p),
                ),
                Shape::Bezier(bezier) => bezier.value(&self.base, p),
                Shape::Elastic(elastic) => elastic.value(&self.base, p),
                Shape::Bounce(bounce) => bounce.value(&self.base, p),
            };
            s + (e - s) * relative
        })
    }

    pub fn clear(&mut self) {
        match &mut self.shape {
            Shape::Linear => {}
            Shape::Bezier(bezier) => bezier.clear(&self.base),
            Shape::Elastic(elastic) => *elastic = Elastic::default(),
            Shape::Bounce(bounce) => *bounce = Bounce::default(),
        }
    }

    pub fn is_default(&self) -> bool {
        match &self.shape {
            Shape::Linear => true,
            Shape::Bezier(bezier) => bezier.is_default(&self.base),
            Shape::Elastic(elastic) => *elastic == Elastic::default(),
            Shape::Bounce(bounce) => *bounce == Bounce::default(),
        }
    }

    /// カーブを180度回転する。`fix_anchors`のときはアンカーを動かさず、形だけを反転する。
    pub fn reverse(&mut self, fix_anchors: bool) {
        match &mut self.shape {
            // 直線はロックに関わらずアンカーだけが動く
            Shape::Linear => {}
            _ if self.base.locked => return,
            Shape::Bezier(bezier) => bezier.reverse(&self.base),
            Shape::Elastic(elastic) => elastic.reversed = !elastic.reversed,
            Shape::Bounce(bounce) => bounce.reversed = !bounce.reversed,
        }
        if !fix_anchors {
            self.base.reverse();
        }
    }

    /// カーブを表す整数値。直線にはない。
    pub fn encode(&self) -> Option<i32> {
        match &self.shape {
            Shape::Linear => None,
            Shape::Bezier(bezier) => Some(bezier.encode(&self.base)),
            Shape::Elastic(elastic) => Some(elastic.encode()),
            Shape::Bounce(bounce) => Some(bounce.encode()),
        }
    }

    pub fn decode(&mut self, code: i32) -> bool {
        if self.base.locked {
            return false;
        }
        match &mut self.shape {
            Shape::Linear => false,
            Shape::Bezier(bezier) => match Bezier::decode(&self.base, code) {
                Some((left, right)) => {
                    bezier.set_handles(&self.base, left, right);
                    true
                }
                None => false,
            },
            Shape::Elastic(elastic) => replace(elastic, Elastic::decode(code)),
            Shape::Bounce(bounce) => replace(bounce, Bounce::decode(code)),
        }
    }

    /// パラメータを`", "`で区切った文字列にする。
    pub fn params_string(&self, precision: usize) -> String {
        let params = match &self.shape {
            Shape::Linear => Vec::new(),
            Shape::Bezier(bezier) => bezier.params(&self.base),
            Shape::Elastic(elastic) => elastic.params(),
            Shape::Bounce(bounce) => bounce.params(),
        };
        params
            .iter()
            .map(|param| format!("{param:.precision$}"))
            .collect::<Vec<_>>()
            .join(", ")
    }

    pub fn set_params(&mut self, params: &[f64]) -> bool {
        if self.base.locked {
            return true;
        }
        match &mut self.shape {
            Shape::Linear => false,
            Shape::Bezier(bezier) => match Bezier::from_params(&self.base, params) {
                Some((left, right)) => {
                    bezier.set_handles(&self.base, left, right);
                    true
                }
                None => false,
            },
            Shape::Elastic(elastic) => elastic.set_params(params),
            Shape::Bounce(bounce) => bounce.set_params(params),
        }
    }

    pub fn to_json(&self) -> Value {
        let mut data = self.base.to_json(self.name());
        match &self.shape {
            Shape::Linear => {}
            Shape::Bezier(bezier) => {
                let (left, right) = (bezier.left.pos(), bezier.right.pos());
                data["handle_left"] = vec![left.x, left.y].into();
                data["handle_right"] = vec![right.x, right.y].into();
            }
            Shape::Elastic(elastic) => {
                data["amplitude"] = elastic.amplitude.into();
                // JSONでは無限大を表せない。減衰が最大のコードを読み取ると無限大になる
                data["frequency"] = elastic.frequency.min(f64::MAX).into();
                data["decay"] = elastic.decay.min(f64::MAX).into();
                data["reversed"] = elastic.reversed.into();
            }
            Shape::Bounce(bounce) => {
                data["cor"] = bounce.cor.into();
                data["period"] = bounce.period.into();
                data["reversed"] = bounce.reversed.into();
            }
        }
        data
    }

    pub fn from_json(data: &Value, strings: &Strings) -> Option<Self> {
        let base = GraphBase::from_json(data, false, strings)?;
        let shape = match get_str(data, "type")? {
            "linear" => Shape::Linear,
            "bezier" => {
                let left = point_from_json(data.get("handle_left")?)?;
                let right = point_from_json(data.get("handle_right")?)?;
                let width = base.width();
                if !real_in_range(left.x, 0., width) || !real_in_range(right.x, -width, 0.) {
                    return None;
                }
                let mut bezier = Bezier::default();
                bezier.set_handles(&base, left, right);
                Shape::Bezier(bezier)
            }
            "elastic" => {
                let elastic = Elastic {
                    amplitude: get_f64(data, "amplitude")?,
                    frequency: get_f64(data, "frequency")?,
                    decay: get_f64(data, "decay")?,
                    reversed: get_bool(data, "reversed")?,
                };
                if !Elastic::is_valid(elastic.amplitude, elastic.frequency, elastic.decay) {
                    return None;
                }
                Shape::Elastic(elastic)
            }
            "bounce" => {
                let bounce = Bounce {
                    cor: get_f64(data, "cor")?,
                    period: get_f64(data, "period")?,
                    reversed: get_bool(data, "reversed")?,
                };
                if !Bounce::is_valid(bounce.cor, bounce.period) {
                    return None;
                }
                Shape::Bounce(bounce)
            }
            _ => return None,
        };
        Some(Self { base, shape })
    }

    fn bezier(&self) -> Option<&Bezier> {
        match &self.shape {
            Shape::Bezier(bezier) => Some(bezier),
            _ => None,
        }
    }

    fn bezier_mut(&mut self) -> Option<&mut Bezier> {
        match &mut self.shape {
            Shape::Bezier(bezier) => Some(bezier),
            _ => None,
        }
    }

    /// ハンドルの座標(絶対座標)。ベジェでなければ`None`。
    pub fn handle(&self, side: HandleSide) -> Option<Point> {
        let bezier = self.bezier()?;
        Some(match side {
            HandleSide::Left => self.base.start + bezier.left.pos(),
            HandleSide::Right => self.base.end + bezier.right.pos(),
        })
    }

    pub fn is_moving_symmetrically(&self) -> bool {
        self.bezier()
            .is_some_and(|bezier| bezier.left.is_symmetric() || bezier.right.is_symmetric())
    }

    fn on_anchor_move_begin(&mut self) {
        if self.base.locked {
            return;
        }
        if let Some(bezier) = self.bezier_mut() {
            bezier.saved_left = bezier.left.pos();
            bezier.saved_right = bezier.right.pos();
            bezier.left.lock_tangent();
            bezier.right.lock_tangent();
        }
    }

    fn on_anchor_moved(&mut self) {
        let base = &self.base;
        if let Shape::Bezier(bezier) = &mut self.shape {
            let (left, right) = (bezier.saved_left, bezier.saved_right);
            bezier.left.move_to(left_anchors(base), left, true, None);
            bezier.right.move_to(right_anchors(base), right, true, None);
        }
    }

    fn on_anchor_move_end(&mut self) {
        if let Some(bezier) = self.bezier_mut() {
            bezier.left.unlock_tangent();
            bezier.right.unlock_tangent();
        }
    }
}

fn replace<T>(target: &mut T, value: Option<T>) -> bool {
    match value {
        Some(value) => {
            *target = value;
            true
        }
        None => false,
    }
}

/// `side`の側で隣り合うセグメントの添字。
pub fn neighbor(chain: &[Segment], index: usize, side: HandleSide) -> Option<usize> {
    match side {
        HandleSide::Left => index.checked_sub(1),
        HandleSide::Right => Some(index + 1).filter(|next| *next < chain.len()),
    }
}

/// アンカーの移動を始める。`side`が`Left`なら始点、`Right`なら終点。
pub fn begin_move_anchor(chain: &mut [Segment], index: usize, side: HandleSide) {
    if chain[index].base.locked {
        return;
    }
    if let Some(neighbor) = neighbor(chain, index, side) {
        chain[neighbor].on_anchor_move_begin();
    }
    chain[index].on_anchor_move_begin();
}

/// アンカーを移動する。隣のセグメントの、同じ位置にあるアンカーも一緒に動く。
pub fn move_anchor(chain: &mut [Segment], index: usize, side: HandleSide, pos: Point) {
    if chain[index].base.locked {
        return;
    }
    if let Some(neighbor) = neighbor(chain, index, side)
        && !chain[index].base.fixed
    {
        place_anchor(chain, index, side, pos);
        let segment = &chain[neighbor].base;
        if !segment.locked {
            if !segment.fixed {
                let pos = match side {
                    HandleSide::Left => chain[index].base.start,
                    HandleSide::Right => chain[index].base.end,
                };
                place_anchor(chain, neighbor, side.opposite(), pos);
            }
            chain[neighbor].on_anchor_moved();
        }
    }
    chain[index].on_anchor_moved();
}

/// アンカーの移動を終える。
pub fn end_move_anchor(chain: &mut [Segment], index: usize, side: HandleSide) {
    if let Some(neighbor) = neighbor(chain, index, side) {
        chain[neighbor].on_anchor_move_end();
    }
    chain[index].on_anchor_move_end();
}

/// 制約を無視して、1つのセグメントのアンカーだけを置く。X座標は隣のセグメントの範囲に収める。
pub fn place_anchor(chain: &mut [Segment], index: usize, side: HandleSide, pos: Point) {
    let neighbor = neighbor(chain, index, side);
    let x = match side {
        HandleSide::Left => {
            let min = neighbor.map_or(0., |i| chain[i].base.start.x);
            clamp(pos.x, min, chain[index].base.end.x)
        }
        HandleSide::Right => {
            let max = neighbor.map_or(1., |i| chain[i].base.end.x);
            clamp(pos.x, chain[index].base.start.x, max)
        }
    };
    let pos = Point::new(x, pos.y);
    match side {
        HandleSide::Left => chain[index].base.start = pos,
        HandleSide::Right => chain[index].base.end = pos,
    }
}

/// ベジェのハンドルの移動を始める。
pub fn begin_move_handle(
    chain: &mut [Segment],
    index: usize,
    side: HandleSide,
    scale: Point,
    ctx: MoveContext,
) {
    if !begin_move_own_handle(&mut chain[index], side, scale, ctx) {
        return;
    }
    // 隣のベジェのハンドルは、長さを保ったまま角度だけを揃える
    if ctx.align_handle
        && let Some(neighbor) = neighbor(chain, index, side)
        && begin_move_own_handle(&mut chain[neighbor], side.opposite(), scale, ctx)
        && let Some(bezier) = chain[neighbor].bezier_mut()
    {
        match side.opposite() {
            HandleSide::Left => bezier.left.lock_length(),
            HandleSide::Right => bezier.right.lock_length(),
        }
    }
}

fn begin_move_own_handle(
    segment: &mut Segment,
    side: HandleSide,
    scale: Point,
    ctx: MoveContext,
) -> bool {
    if segment.base.locked {
        return false;
    }
    let base = &segment.base;
    let Shape::Bezier(bezier) = &mut segment.shape else {
        return false;
    };
    match side {
        HandleSide::Left => bezier.left.begin_move(left_anchors(base), scale, ctx.keys),
        HandleSide::Right => bezier
            .right
            .begin_move(right_anchors(base), scale, ctx.keys),
    }
    true
}

/// ハンドルを移動した経路。連動の範囲を決める。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MoveCause {
    /// ユーザーが直接動かした。
    Direct,
    /// 反対側のハンドルと対称に動かした。
    Symmetric,
    /// 隣のベジェのハンドルに揃えて動かした。
    Aligned,
}

/// ベジェのハンドルを移動する。`pos`は絶対座標。
///
/// 対称移動のキーが押されていれば反対側のハンドルも、ハンドルを揃える設定なら隣のハンドルも動かす。
pub fn move_handle(
    chain: &mut [Segment],
    index: usize,
    side: HandleSide,
    pos: Point,
    keep_angle: bool,
    ctx: MoveContext,
) {
    move_handle_by(chain, index, side, pos, keep_angle, ctx, MoveCause::Direct);
}

fn move_handle_by(
    chain: &mut [Segment],
    index: usize,
    side: HandleSide,
    pos: Point,
    keep_angle: bool,
    ctx: MoveContext,
    cause: MoveCause,
) {
    let segment = &mut chain[index];
    if segment.base.locked {
        return;
    }
    let keys = (cause != MoveCause::Aligned).then_some(ctx.keys);
    if !set_handle(segment, side, pos, keep_angle, keys) {
        return;
    }
    let base = &segment.base;
    let (start, end) = (base.start, base.end);
    let Some(bezier) = segment.bezier() else {
        return;
    };
    let handle = match side {
        HandleSide::Left => &bezier.left,
        HandleSide::Right => &bezier.right,
    };
    let (offset, scale) = (handle.pos(), handle.scale());
    let (began, symmetric, ended) = (
        handle.symmetric_began(),
        handle.is_symmetric(),
        handle.symmetric_ended(),
    );

    if cause == MoveCause::Direct {
        let opposite = side.opposite();
        if began {
            begin_move_handle(chain, index, opposite, scale, ctx);
        }
        if symmetric {
            let origin = match opposite {
                HandleSide::Left => start,
                HandleSide::Right => end,
            };
            let pos = origin - offset;
            move_handle_by(
                chain,
                index,
                opposite,
                pos,
                false,
                ctx,
                MoveCause::Symmetric,
            );
        }
        if ended {
            end_move_handle(chain, index, opposite);
        }
    }
    if cause != MoveCause::Aligned
        && ctx.align_handle
        && let Some(neighbor) = neighbor(chain, index, side)
    {
        let origin = match side {
            HandleSide::Left => start,
            HandleSide::Right => end,
        };
        let pos = origin - offset;
        let side = side.opposite();
        move_handle_by(chain, neighbor, side, pos, true, ctx, MoveCause::Aligned);
    }
}

/// ハンドルを1つだけ動かす。`pos`は絶対座標。ベジェでなければ`false`を返す。
pub fn set_handle(
    segment: &mut Segment,
    side: HandleSide,
    pos: Point,
    keep_angle: bool,
    keys: Option<Modifiers>,
) -> bool {
    let base = &segment.base;
    let Shape::Bezier(bezier) = &mut segment.shape else {
        return false;
    };
    match side {
        HandleSide::Left => {
            bezier
                .left
                .move_to(left_anchors(base), pos - base.start, keep_angle, keys);
        }
        HandleSide::Right => {
            bezier
                .right
                .move_to(right_anchors(base), pos - base.end, keep_angle, keys);
        }
    }
    true
}

/// ベジェのハンドルの移動を終える。
pub fn end_move_handle(chain: &mut [Segment], index: usize, side: HandleSide) {
    end_move_own_handle(&mut chain[index], side);
    if let Some(neighbor) = neighbor(chain, index, side) {
        end_move_own_handle(&mut chain[neighbor], side.opposite());
    }
}

fn end_move_own_handle(segment: &mut Segment, side: HandleSide) {
    if let Some(bezier) = segment.bezier_mut() {
        match side {
            HandleSide::Left => bezier.left.end_move(),
            HandleSide::Right => bezier.right.end_move(),
        }
    }
}
