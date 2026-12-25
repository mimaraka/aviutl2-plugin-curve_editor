//! グラフで表すカーブに共通するデータ。

use serde_json::{Value, json};

use crate::core::geom::{Point, real_in_range};
use crate::core::id::{CurveId, next_id};
use crate::core::json::as_f64;
use crate::core::modifier::Modifier;
use crate::core::strings::Strings;

#[derive(Debug)]
pub struct GraphBase {
    id: CurveId,
    pub locked: bool,
    pub start: Point,
    pub end: Point,
    /// 両端のアンカーを固定するか(グラフ全体を表すカーブで使う)。
    pub fixed: bool,
    pub modifiers: Vec<Modifier>,
}

impl GraphBase {
    pub fn new(start: Point, end: Point, fixed: bool) -> Self {
        Self {
            id: next_id(),
            locked: false,
            start,
            end,
            fixed,
            modifiers: Vec::new(),
        }
    }

    pub fn unit(fixed: bool) -> Self {
        Self::new(Point::new(0., 0.), Point::new(1., 1.), fixed)
    }

    pub fn id(&self) -> CurveId {
        self.id
    }

    pub fn width(&self) -> f64 {
        self.end.x - self.start.x
    }

    pub fn height(&self) -> f64 {
        self.end.y - self.start.y
    }

    /// 新しいIDを持つ複製を作る。
    pub fn duplicate(&self) -> Self {
        Self {
            id: next_id(),
            locked: self.locked,
            start: self.start,
            end: self.end,
            fixed: self.fixed,
            modifiers: self.modifiers.clone(),
        }
    }

    /// IDを維持したまま、内容だけを`other`で置き換える。
    pub fn assign(&mut self, other: &Self) {
        self.locked = other.locked;
        self.start = other.start;
        self.end = other.end;
        self.fixed = other.fixed;
        self.modifiers = other.modifiers.clone();
    }

    /// 区間内での進捗(0~1)。幅のない区間では、終点に達したものとして扱う。
    pub fn relative_progress(&self, progress: f64) -> f64 {
        if self.width() == 0. {
            return if progress < self.start.x { 0. } else { 1. };
        }
        crate::core::geom::clamp((progress - self.start.x) / self.width(), 0., 1.)
    }

    /// カーブの関数`inner`に、有効なモディファイアを順に適用した値を返す。
    pub fn modified(
        &self,
        progress: f64,
        start: f64,
        end: f64,
        inner: &dyn Fn(f64, f64, f64) -> f64,
    ) -> f64 {
        fn apply(
            base: &GraphBase,
            modifiers: &[Modifier],
            (progress, start, end): (f64, f64, f64),
            inner: &dyn Fn(f64, f64, f64) -> f64,
        ) -> f64 {
            match modifiers.split_last() {
                None => inner(progress, start, end),
                Some((last, rest)) if last.enabled => {
                    last.apply(base.start, base.end, progress, start, end, &|p, s, e| {
                        apply(base, rest, (p, s, e), inner)
                    })
                }
                Some((_, rest)) => apply(base, rest, (progress, start, end), inner),
            }
        }
        apply(self, &self.modifiers, (progress, start, end), inner)
    }

    /// 180度回転した位置へ動かす。
    pub fn reverse(&mut self) {
        let one = Point::new(1., 1.);
        (self.start, self.end) = (one - self.end, one - self.start);
    }

    pub fn to_json(&self, type_name: &str) -> Value {
        json!({
            "type": type_name,
            "start": [self.start.x, self.start.y],
            "end": [self.end.x, self.end.y],
            "modifiers": self.modifiers.iter().map(Modifier::to_json).collect::<Vec<_>>(),
        })
    }

    pub fn from_json(data: &Value, fixed: bool, strings: &Strings) -> Option<Self> {
        let start = point_from_json(data.get("start")?)?;
        let end = point_from_json(data.get("end")?)?;
        if !real_in_range(start.x, 0., 1.) || !real_in_range(end.x, 0., 1.) || end.x < start.x {
            return None;
        }
        let mut base = Self::new(start, end, fixed);
        base.modifiers = data
            .get("modifiers")?
            .as_array()?
            .iter()
            .map(|modifier| Modifier::from_json(modifier, strings))
            .collect::<Option<_>>()?;
        Some(base)
    }
}

pub fn point_from_json(data: &Value) -> Option<Point> {
    Some(Point::new(as_f64(data.get(0)?)?, as_f64(data.get(1)?)?))
}
