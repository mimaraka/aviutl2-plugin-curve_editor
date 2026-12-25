//! 編集中のカーブ一式。

use super::curve::base::GraphBase;
use super::curve::bounce::Bounce;
use super::curve::elastic::Elastic;
use super::curve::normal::NormalCurve;
use super::curve::script::ScriptCurve;
use super::curve::segment::{Segment, Shape};
use super::curve::{Curve, CurveMut, CurveRef, FindCurve, ValueCurve};
use super::geom::Point;
use super::id::CurveId;
use super::script::CurveSource;
use super::types::{EditMode, SegmentType};

/// IDカーブ(「標準」「値指定」「スクリプト」)の番号の上限。
pub const CURVE_ID_MAX: usize = 524288;

/// 番号で切り替えて編集するカーブの一覧。必ず1つ以上のカーブを持つ。
#[derive(Debug)]
pub struct IndexedCurves<T> {
    curves: Vec<T>,
    index: usize,
}

impl<T: Default> Default for IndexedCurves<T> {
    fn default() -> Self {
        Self {
            curves: vec![T::default()],
            index: 0,
        }
    }
}

impl<T: Default> IndexedCurves<T> {
    /// 空の場合は既定のカーブを1つ加える。
    pub fn from_curves(mut curves: Vec<T>) -> Self {
        if curves.is_empty() {
            curves.push(T::default());
        }
        Self { curves, index: 0 }
    }

    pub fn curves(&self) -> &[T] {
        &self.curves
    }

    pub fn curves_mut(&mut self) -> &mut [T] {
        &mut self.curves
    }

    pub fn index(&self) -> usize {
        self.index
    }

    pub fn len(&self) -> usize {
        self.curves.len()
    }

    pub fn get(&self, index: usize) -> Option<&T> {
        self.curves.get(index)
    }

    pub fn current(&self) -> &T {
        &self.curves[self.index]
    }

    pub fn current_mut(&mut self) -> &mut T {
        &mut self.curves[self.index]
    }

    /// 番号を切り替える。末尾の次の番号を指定すると、新しいカーブを作る。
    pub fn set_index(&mut self, index: usize) -> bool {
        if index > self.curves.len() {
            return false;
        }
        if index == self.curves.len() {
            self.curves.push(T::default());
        }
        self.index = index;
        true
    }

    pub fn push(&mut self, curve: T) {
        self.curves.push(curve);
    }

    /// 条件に合うカーブの番号を返す。なければ`new`で作って末尾に加える。編集中の番号は変えない。
    fn find_or_push(&mut self, matches: impl Fn(&T) -> bool, new: impl FnOnce() -> T) -> usize {
        let found = self.curves.iter().position(matches);
        found.unwrap_or_else(|| {
            self.curves.push(new());
            self.curves.len() - 1
        })
    }

    /// 末尾のカーブを削除する。最後の1つは削除しない。
    pub fn pop(&mut self) {
        if self.curves.len() > 1 {
            self.curves.pop();
            self.index = self.index.min(self.curves.len() - 1);
        }
    }

    pub fn jump_to_last(&mut self) {
        self.index = self.curves.len() - 1;
    }

    pub fn is_last(&self) -> bool {
        self.index == self.curves.len() - 1
    }

    pub fn is_max(&self) -> bool {
        self.index == CURVE_ID_MAX
    }
}

#[derive(Debug)]
pub struct Editor {
    pub normal: IndexedCurves<NormalCurve>,
    pub value: IndexedCurves<ValueCurve>,
    pub script: IndexedCurves<ScriptCurve>,
    pub bezier: Segment,
    pub elastic: Segment,
    pub bounce: Segment,
    /// コピーした「標準」カーブ。
    pub clipboard: Option<NormalCurve>,
}

impl Default for Editor {
    fn default() -> Self {
        Self {
            normal: IndexedCurves::default(),
            value: IndexedCurves::default(),
            script: IndexedCurves::default(),
            bezier: Segment::with_type(GraphBase::unit(true), SegmentType::Bezier),
            elastic: Segment::with_type(elastic_base(true), SegmentType::Elastic),
            bounce: Segment::with_type(GraphBase::unit(true), SegmentType::Bounce),
            clipboard: None,
        }
    }
}

/// 振動モードのグラフは、振幅のハンドルの余白をとるために終点の高さを0.5にする。
pub fn elastic_base(fixed: bool) -> GraphBase {
    GraphBase::new(Point::new(0., 0.), Point::new(1., 0.5), fixed)
}

impl Editor {
    /// プロジェクトに保存するカーブを初期化する。
    pub fn reset_indexed(&mut self) {
        self.normal = IndexedCurves::default();
        self.value = IndexedCurves::default();
        self.script = IndexedCurves::default();
    }

    pub fn curve(&self, mode: EditMode) -> CurveRef<'_> {
        let segment = |segment| CurveRef::Segment(std::slice::from_ref(segment), 0);
        match mode {
            EditMode::Normal => CurveRef::Normal(self.normal.current()),
            EditMode::Value => CurveRef::Value(self.value.current()),
            EditMode::Bezier => segment(&self.bezier),
            EditMode::Elastic => segment(&self.elastic),
            EditMode::Bounce => segment(&self.bounce),
            EditMode::Script => CurveRef::Script(self.script.current()),
        }
    }

    pub fn curve_id(&self, mode: EditMode) -> CurveId {
        match self.curve(mode) {
            CurveRef::Script(curve) => curve.id(),
            other => other.graph().map_or(0, GraphBase::id),
        }
    }

    /// 1つの整数値で表せるモードのカーブ。
    pub fn numeric(&self, mode: EditMode) -> Option<&Segment> {
        match mode {
            EditMode::Bezier => Some(&self.bezier),
            EditMode::Elastic => Some(&self.elastic),
            EditMode::Bounce => Some(&self.bounce),
            _ => None,
        }
    }

    pub fn numeric_mut(&mut self, mode: EditMode) -> Option<&mut Segment> {
        match mode {
            EditMode::Bezier => Some(&mut self.bezier),
            EditMode::Elastic => Some(&mut self.elastic),
            EditMode::Bounce => Some(&mut self.bounce),
            _ => None,
        }
    }

    pub fn index(&self, mode: EditMode) -> usize {
        match mode {
            EditMode::Normal => self.normal.index(),
            EditMode::Value => self.value.index(),
            EditMode::Script => self.script.index(),
            _ => 0,
        }
    }

    pub fn set_index(&mut self, mode: EditMode, index: usize) -> bool {
        match mode {
            EditMode::Normal => self.normal.set_index(index),
            EditMode::Value => self.value.set_index(index),
            EditMode::Script => self.script.set_index(index),
            _ => false,
        }
    }

    pub fn jump_to_last(&mut self, mode: EditMode) {
        match mode {
            EditMode::Normal => self.normal.jump_to_last(),
            EditMode::Value => self.value.jump_to_last(),
            EditMode::Script => self.script.jump_to_last(),
            _ => {}
        }
    }

    pub fn is_last(&self, mode: EditMode) -> bool {
        match mode {
            EditMode::Normal => self.normal.is_last(),
            EditMode::Value => self.value.is_last(),
            EditMode::Script => self.script.is_last(),
            _ => false,
        }
    }

    pub fn pop(&mut self, mode: EditMode) {
        match mode {
            EditMode::Normal => self.normal.pop(),
            EditMode::Value => self.value.pop(),
            EditMode::Script => self.script.pop(),
            _ => {}
        }
    }

    /// 編集中のカーブをトラックバーに適用するときのパラメータ。
    pub fn track_param(&self, mode: EditMode) -> i32 {
        match self.numeric(mode) {
            Some(curve) => curve.encode().unwrap_or_default(),
            None => index_param(mode, self.index(mode)),
        }
    }

    /// プリセットのカーブをトラックバーに適用するときのパラメータ。
    ///
    /// コードで表せないカーブは、IDの一覧に加えて参照する。ロックされた同じ内容のカーブが
    /// 既にあれば、それを使う。編集中のカーブには影響しない。
    pub fn preset_track_param(&mut self, preset: &Curve) -> Option<i32> {
        let mode = preset.as_ref().edit_mode()?;
        let content = preset.to_json();
        let index = match preset {
            Curve::Segment(curve) => return curve.encode(),
            Curve::Normal(preset) => self.normal.find_or_push(
                |curve| curve.base.locked && curve.to_json() == content,
                || preset.duplicate(),
            ),
            Curve::Value(preset) => self.value.find_or_push(
                |curve| curve.base.locked && curve.base.to_json("value") == content,
                || ValueCurve {
                    base: preset.base.duplicate(),
                },
            ),
            Curve::Script(preset) => self.script.find_or_push(
                |curve| curve.locked && curve.to_json() == content,
                || preset.duplicate(),
            ),
        };
        Some(index_param(mode, index))
    }
}

/// 番号で切り替えて編集するカーブを、トラックバー移動スクリプトに渡すときの値。
fn index_param(mode: EditMode, index: usize) -> i32 {
    let number = index as i32 + 1;
    match mode {
        EditMode::Value => -number,
        EditMode::Script => CURVE_ID_MAX as i32 + number,
        _ => number,
    }
}

impl CurveSource for Editor {
    fn curve_value(
        &self,
        mode: EditMode,
        param: i32,
        progress: f64,
        start: f64,
        end: f64,
    ) -> Option<f64> {
        let index = || usize::try_from(param.checked_sub(1)?).ok();
        let numeric = |shape: Shape| {
            let mut curve = Segment::new(GraphBase::unit(false), shape);
            curve
                .decode(param)
                .then(|| curve.value(progress, start, end))
        };
        match mode {
            EditMode::Normal => Some(self.normal.get(index()?)?.value(progress, start, end)),
            EditMode::Script => Some(self.script.get(index()?)?.value(self, progress, start, end)),
            EditMode::Bezier => numeric(Shape::Bezier(Default::default())),
            EditMode::Elastic => numeric(Shape::Elastic(Elastic::default())),
            EditMode::Bounce => numeric(Shape::Bounce(Bounce::default())),
            EditMode::Value => None,
        }
    }
}

impl FindCurve for Editor {
    fn find(&self, id: CurveId) -> Option<CurveRef<'_>> {
        self.normal
            .current()
            .find(id)
            .or_else(|| self.bezier.find(id))
            .or_else(|| self.elastic.find(id))
            .or_else(|| self.bounce.find(id))
            .or_else(|| find_in(self.normal.curves(), id))
            .or_else(|| find_in(self.value.curves(), id))
            .or_else(|| find_in(self.script.curves(), id))
    }

    fn find_mut(&mut self, id: CurveId) -> Option<CurveMut<'_>> {
        if self.normal.current().find(id).is_some() {
            return self.normal.current_mut().find_mut(id);
        }
        self.bezier
            .find_mut(id)
            .or_else(|| self.elastic.find_mut(id))
            .or_else(|| self.bounce.find_mut(id))
            .or_else(|| find_mut_in(self.normal.curves_mut(), id))
            .or_else(|| find_mut_in(self.value.curves_mut(), id))
            .or_else(|| find_mut_in(self.script.curves_mut(), id))
    }
}

fn find_in<T: FindCurve>(curves: &[T], id: CurveId) -> Option<CurveRef<'_>> {
    curves.iter().find_map(|curve| curve.find(id))
}

fn find_mut_in<T: FindCurve>(curves: &mut [T], id: CurveId) -> Option<CurveMut<'_>> {
    curves.iter_mut().find_map(|curve| curve.find_mut(id))
}
