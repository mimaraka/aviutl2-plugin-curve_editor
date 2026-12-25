//! カーブの種類と、IDによる参照。

pub mod base;
pub mod bezier;
pub mod bounce;
pub mod elastic;
pub mod handle;
pub mod normal;
pub mod script;
pub mod segment;

use serde_json::Value;

use self::base::GraphBase;
use self::normal::NormalCurve;
use self::script::ScriptCurve;
use self::segment::Segment;
use super::id::CurveId;
use super::json::get_str;
use super::strings::{StringId, Strings};
use super::types::EditMode;

/// 「値指定」カーブ。
///
/// 元のプラグインでも未実装で、常に0を返す。設定やプリセットの互換性のために種類だけを残している。
#[derive(Debug)]
pub struct ValueCurve {
    pub base: GraphBase,
}

impl Default for ValueCurve {
    fn default() -> Self {
        Self {
            base: GraphBase::unit(false),
        }
    }
}

impl ValueCurve {
    pub fn value(&self, progress: f64, start: f64, end: f64) -> f64 {
        self.base.modified(progress, start, end, &|_, _, _| 0.)
    }
}

/// 任意の種類のカーブ。
#[derive(Debug)]
pub enum Curve {
    Normal(NormalCurve),
    Value(ValueCurve),
    /// ベジェ・振動・バウンス・直線。
    Segment(Segment),
    Script(ScriptCurve),
}

/// IDで見つけたカーブへの参照。
#[derive(Debug, Clone, Copy)]
pub enum CurveRef<'a> {
    Normal(&'a NormalCurve),
    Value(&'a ValueCurve),
    /// 区間と、それを含むチェーン。
    Segment(&'a [Segment], usize),
    Script(&'a ScriptCurve),
}

/// IDで見つけたカーブへの可変参照。
#[derive(Debug)]
pub enum CurveMut<'a> {
    Normal(&'a mut NormalCurve),
    Value(&'a mut ValueCurve),
    Segment(&'a mut [Segment], usize),
    Script(&'a mut ScriptCurve),
}

/// IDでカーブを探せるもの。「標準」カーブは、その中の区間も探す対象になる。
pub trait FindCurve {
    fn find(&self, id: CurveId) -> Option<CurveRef<'_>>;
    fn find_mut(&mut self, id: CurveId) -> Option<CurveMut<'_>>;
}

impl FindCurve for NormalCurve {
    fn find(&self, id: CurveId) -> Option<CurveRef<'_>> {
        if self.base.id() == id {
            return Some(CurveRef::Normal(self));
        }
        let index = self.position(id)?;
        Some(CurveRef::Segment(self.segments(), index))
    }

    fn find_mut(&mut self, id: CurveId) -> Option<CurveMut<'_>> {
        if self.base.id() == id {
            return Some(CurveMut::Normal(self));
        }
        let index = self.position(id)?;
        Some(CurveMut::Segment(self.segments_mut(), index))
    }
}

impl FindCurve for ValueCurve {
    fn find(&self, id: CurveId) -> Option<CurveRef<'_>> {
        (self.base.id() == id).then_some(CurveRef::Value(self))
    }

    fn find_mut(&mut self, id: CurveId) -> Option<CurveMut<'_>> {
        (self.base.id() == id).then_some(CurveMut::Value(self))
    }
}

impl FindCurve for Segment {
    fn find(&self, id: CurveId) -> Option<CurveRef<'_>> {
        (self.id() == id).then_some(CurveRef::Segment(std::slice::from_ref(self), 0))
    }

    fn find_mut(&mut self, id: CurveId) -> Option<CurveMut<'_>> {
        (self.id() == id).then_some(CurveMut::Segment(std::slice::from_mut(self), 0))
    }
}

impl FindCurve for ScriptCurve {
    fn find(&self, id: CurveId) -> Option<CurveRef<'_>> {
        (self.id() == id).then_some(CurveRef::Script(self))
    }

    fn find_mut(&mut self, id: CurveId) -> Option<CurveMut<'_>> {
        (self.id() == id).then_some(CurveMut::Script(self))
    }
}

impl FindCurve for Curve {
    fn find(&self, id: CurveId) -> Option<CurveRef<'_>> {
        match self {
            Curve::Normal(curve) => curve.find(id),
            Curve::Value(curve) => curve.find(id),
            Curve::Segment(curve) => curve.find(id),
            Curve::Script(curve) => curve.find(id),
        }
    }

    fn find_mut(&mut self, id: CurveId) -> Option<CurveMut<'_>> {
        match self {
            Curve::Normal(curve) => curve.find_mut(id),
            Curve::Value(curve) => curve.find_mut(id),
            Curve::Segment(curve) => curve.find_mut(id),
            Curve::Script(curve) => curve.find_mut(id),
        }
    }
}

impl CurveRef<'_> {
    pub fn name(self) -> &'static str {
        match self {
            CurveRef::Normal(_) => "normal",
            CurveRef::Value(_) => "value",
            CurveRef::Segment(chain, index) => chain[index].name(),
            CurveRef::Script(_) => "script",
        }
    }

    pub fn label(self) -> StringId {
        match self {
            CurveRef::Normal(_) => StringId::CurveTypeNormal,
            CurveRef::Value(_) => StringId::CurveTypeValue,
            CurveRef::Segment(chain, index) => chain[index].label(),
            CurveRef::Script(_) => StringId::CurveTypeScript,
        }
    }

    /// このカーブを単独で編集するモード。直線には対応するモードがない。
    pub fn edit_mode(self) -> Option<EditMode> {
        match self {
            CurveRef::Normal(_) => Some(EditMode::Normal),
            CurveRef::Value(_) => Some(EditMode::Value),
            CurveRef::Segment(chain, index) => chain[index].edit_mode(),
            CurveRef::Script(_) => Some(EditMode::Script),
        }
    }

    pub fn is_locked(self) -> bool {
        match self {
            CurveRef::Script(curve) => curve.locked,
            other => other.graph().is_some_and(|base| base.locked),
        }
    }

    /// グラフで表すカーブに共通するデータ。スクリプトにはない。
    pub fn graph(&self) -> Option<&GraphBase> {
        match self {
            CurveRef::Normal(curve) => Some(&curve.base),
            CurveRef::Value(curve) => Some(&curve.base),
            CurveRef::Segment(chain, index) => Some(&chain[*index].base),
            CurveRef::Script(_) => None,
        }
    }

    /// グラフで表すカーブの値。スクリプトの場合は`None`。
    pub fn graph_value(self, progress: f64, start: f64, end: f64) -> Option<f64> {
        match self {
            CurveRef::Normal(curve) => Some(curve.value(progress, start, end)),
            CurveRef::Value(curve) => Some(curve.value(progress, start, end)),
            CurveRef::Segment(chain, index) => Some(chain[index].value(progress, start, end)),
            CurveRef::Script(_) => None,
        }
    }

    pub fn duplicate(self) -> Curve {
        match self {
            CurveRef::Normal(curve) => Curve::Normal(curve.duplicate()),
            CurveRef::Value(curve) => Curve::Value(ValueCurve {
                base: curve.base.duplicate(),
            }),
            CurveRef::Segment(chain, index) => Curve::Segment(chain[index].duplicate()),
            CurveRef::Script(curve) => Curve::Script(curve.duplicate()),
        }
    }
}

impl CurveMut<'_> {
    pub fn set_locked(self, locked: bool) {
        match self {
            CurveMut::Normal(curve) => curve.set_locked(locked),
            CurveMut::Value(curve) => curve.base.locked = locked,
            CurveMut::Segment(chain, index) => chain[index].base.locked = locked,
            CurveMut::Script(curve) => curve.locked = locked,
        }
    }

    pub fn graph_mut(&mut self) -> Option<&mut GraphBase> {
        match self {
            CurveMut::Normal(curve) => Some(&mut curve.base),
            CurveMut::Value(curve) => Some(&mut curve.base),
            CurveMut::Segment(chain, index) => Some(&mut chain[*index].base),
            CurveMut::Script(_) => None,
        }
    }
}

impl Curve {
    pub fn id(&self) -> CurveId {
        match self {
            Curve::Normal(curve) => curve.base.id(),
            Curve::Value(curve) => curve.base.id(),
            Curve::Segment(curve) => curve.id(),
            Curve::Script(curve) => curve.id(),
        }
    }

    pub fn as_ref(&self) -> CurveRef<'_> {
        match self {
            Curve::Normal(curve) => CurveRef::Normal(curve),
            Curve::Value(curve) => CurveRef::Value(curve),
            Curve::Segment(curve) => CurveRef::Segment(std::slice::from_ref(curve), 0),
            Curve::Script(curve) => CurveRef::Script(curve),
        }
    }

    pub fn as_mut(&mut self) -> CurveMut<'_> {
        match self {
            Curve::Normal(curve) => CurveMut::Normal(curve),
            Curve::Value(curve) => CurveMut::Value(curve),
            Curve::Segment(curve) => CurveMut::Segment(std::slice::from_mut(curve), 0),
            Curve::Script(curve) => CurveMut::Script(curve),
        }
    }

    pub fn to_json(&self) -> Value {
        match self {
            Curve::Normal(curve) => curve.to_json(),
            Curve::Value(curve) => curve.base.to_json("value"),
            Curve::Segment(curve) => curve.to_json(),
            Curve::Script(curve) => curve.to_json(),
        }
    }

    pub fn from_json(data: &Value, strings: &Strings) -> Option<Self> {
        Some(match get_str(data, "type")? {
            "normal" => Curve::Normal(NormalCurve::from_json(data, strings)?),
            "value" => Curve::Value(ValueCurve {
                base: GraphBase::from_json(data, false, strings)?,
            }),
            "script" => Curve::Script(ScriptCurve::from_json(data)?),
            _ => Curve::Segment(Segment::from_json(data, strings)?),
        })
    }
}

/// `progress`での傾きを数値微分で求める。
pub fn velocity(value: impl Fn(f64) -> f64, progress: f64) -> f64 {
    const DELTA: f64 = 0.000001;
    let (before, after) = if progress <= DELTA {
        (progress, progress + DELTA)
    } else {
        (progress - DELTA, progress)
    };
    (value(after) - value(before)) * (1. / DELTA)
}
