//! プリセットとコレクション。

use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};

use super::curve::base::GraphBase;
use super::curve::bounce::Bounce;
use super::curve::elastic::Elastic;
use super::curve::segment::{Segment, Shape};
use super::curve::{Curve, CurveMut, CurveRef, FindCurve};
use super::id::CurveId;
use super::json::{as_i64, get_bool, get_str, get_u32};
use super::strings::{StringId, Strings};
use super::types::{SortBy, SortOrder};

pub type CollectionId = u32;

/// すべてのプリセットを表示する、見かけ上のコレクション。
pub const COLLECTION_ALL: CollectionId = 0;
/// 最初から用意されているプリセット。保存も編集もしない。
pub const COLLECTION_DEFAULT: CollectionId = 1;
/// ユーザーが作成したプリセットの既定の保存先。
pub const COLLECTION_ROOT: CollectionId = 2;

/// 名前とカーブのコード。
const DEFAULT_PRESETS: [(&str, i32); 37] = [
    ("linear", 345633042),
    ("easeInSine", -343094698),
    ("easeOutSine", 344859039),
    ("easeInOutSine", 343215240),
    ("easeOutInSine", -343215241),
    ("easeInQuad", -342375882),
    ("easeOutQuad", 344924375),
    ("easeInOutQuad", 342692472),
    ("easeOutInQuad", -342692473),
    ("easeInCubic", -341264962),
    ("easeOutCubic", 343552071),
    ("easeInOutCubic", 341385552),
    ("easeOutInCubic", -341385553),
    ("easeInQuart", -340742168),
    ("easeOutQuart", 342375817),
    ("easeInOutQuart", 340666746),
    ("easeOutInQuart", -340666747),
    ("easeInQuint", -340546113),
    ("easeOutQuint", 341460956),
    ("easeInOutQuint", 340209324),
    ("easeOutInQuint", -340209325),
    ("easeInExpo", -340154025),
    ("easeOutExpo", 341068868),
    ("easeInOutExpo", 339947940),
    ("easeOutInExpo", -339947941),
    ("easeInCirc", -42106373),
    ("easeOutCirc", 342044512),
    ("easeInOutCirc", 340078632),
    ("easeOutInCirc", -340078633),
    ("easeInBack", -710932937),
    ("easeOutBack", 343296340),
    ("easeInOutBack", 737186274),
    ("easeOutInBack", -737186275),
    ("easeInElastic", -1544896),
    ("easeOutElastic", 1544896),
    ("easeInBounce", -10758499),
    ("easeOutBounce", 10758499),
];

#[derive(Debug)]
pub struct Preset {
    pub collection: CollectionId,
    pub name: String,
    /// 作成日時(UNIX時間、秒)。
    pub date: Option<i64>,
    curve: Curve,
}

impl Preset {
    fn new(collection: CollectionId, name: String, date: Option<i64>, mut curve: Curve) -> Self {
        // プリセットのカーブは、一覧での表示中に変更されないようロックしておく
        curve.as_mut().set_locked(true);
        Self {
            collection,
            name,
            date,
            curve,
        }
    }

    /// プリセットはカーブのIDで識別する。
    pub fn id(&self) -> CurveId {
        self.curve.id()
    }

    pub fn curve(&self) -> &Curve {
        &self.curve
    }

    fn to_json(&self, omit_date: bool) -> Value {
        let mut data = json!({ "name": self.name, "curve": self.curve.to_json() });
        if let Some(date) = self.date.filter(|_| !omit_date) {
            data["date"] = date.into();
        }
        data
    }

    fn from_json(collection: CollectionId, data: &Value, strings: &Strings) -> Option<Self> {
        let date = match data.get("date") {
            Some(date) => Some(as_i64(date)?),
            None => None,
        };
        Some(Self::new(
            collection,
            get_str(data, "name")?.to_owned(),
            date,
            Curve::from_json(data.get("curve")?, strings)?,
        ))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Collection {
    pub id: CollectionId,
    pub name: String,
}

/// 一覧に表示するカーブの種類。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Filter {
    pub normal: bool,
    pub value: bool,
    pub bezier: bool,
    pub elastic: bool,
    pub bounce: bool,
    pub script: bool,
}

impl Default for Filter {
    fn default() -> Self {
        Self {
            normal: true,
            value: true,
            bezier: true,
            elastic: true,
            bounce: true,
            script: true,
        }
    }
}

impl Filter {
    pub fn to_json(self) -> Value {
        json!({
            "typeNormal": self.normal,
            "typeValue": self.value,
            "typeBezier": self.bezier,
            "typeElastic": self.elastic,
            "typeBounce": self.bounce,
            "typeScript": self.script,
        })
    }

    fn from_json(data: &Value) -> Option<Self> {
        Some(Self {
            normal: get_bool(data, "typeNormal")?,
            value: get_bool(data, "typeValue")?,
            bezier: get_bool(data, "typeBezier")?,
            elastic: get_bool(data, "typeElastic")?,
            bounce: get_bool(data, "typeBounce")?,
            script: get_bool(data, "typeScript")?,
        })
    }
}

/// 一覧の並べ替えと絞り込み。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ListSettings {
    pub sort_by: SortBy,
    pub sort_order: SortOrder,
    pub filter: Filter,
}

impl Default for ListSettings {
    fn default() -> Self {
        Self {
            sort_by: SortBy::Null,
            sort_order: SortOrder::Asc,
            filter: Filter::default(),
        }
    }
}

#[derive(Debug)]
pub struct Presets {
    presets: Vec<Preset>,
    collections: Vec<Collection>,
    next_collection: CollectionId,
    current_collection: CollectionId,
    pub list: ListSettings,
}

impl Presets {
    pub fn new(strings: &Strings) -> Self {
        let collections = [
            (COLLECTION_ALL, StringId::CollectionNameAll),
            (COLLECTION_DEFAULT, StringId::CollectionNameDefault),
            (COLLECTION_ROOT, StringId::CollectionNameUser),
        ]
        .map(|(id, name)| Collection {
            id,
            name: strings.get(name).to_owned(),
        })
        .to_vec();
        let presets = DEFAULT_PRESETS
            .iter()
            .filter_map(|(name, code)| {
                let curve = Curve::Segment(segment_from_code(*code)?);
                Some(Preset::new(
                    COLLECTION_DEFAULT,
                    (*name).to_owned(),
                    None,
                    curve,
                ))
            })
            .collect();
        Self {
            presets,
            collections,
            next_collection: COLLECTION_ROOT + 1,
            current_collection: COLLECTION_ALL,
            list: ListSettings::default(),
        }
    }

    pub fn presets(&self) -> &[Preset] {
        &self.presets
    }

    pub fn collections(&self) -> &[Collection] {
        &self.collections
    }

    pub fn current_collection(&self) -> CollectionId {
        self.current_collection
    }

    /// 存在しないコレクションは無視する。
    pub fn set_current_collection(&mut self, id: CollectionId) {
        if self
            .collections
            .iter()
            .any(|collection| collection.id == id)
        {
            self.current_collection = id;
        }
    }

    pub fn is_custom(id: CollectionId) -> bool {
        id > COLLECTION_ROOT
    }

    pub fn collection_name(&self, id: CollectionId) -> &str {
        self.collections
            .iter()
            .find(|collection| collection.id == id)
            .map_or("", |collection| &collection.name)
    }

    pub fn get(&self, id: CurveId) -> Option<&Preset> {
        self.presets.iter().find(|preset| preset.id() == id)
    }

    /// 選択中のコレクションにプリセットを追加する。追加できないコレクションの場合は「ユーザー」に追加する。
    pub fn add(&mut self, curve: Curve, name: String) {
        let collection = if Self::is_custom(self.current_collection) {
            self.current_collection
        } else {
            COLLECTION_ROOT
        };
        self.presets
            .push(Preset::new(collection, name, Some(now()), curve));
    }

    pub fn remove(&mut self, id: CurveId) {
        self.presets.retain(|preset| preset.id() != id);
    }

    pub fn rename(&mut self, id: CurveId, name: String) {
        if let Some(preset) = self.presets.iter_mut().find(|preset| preset.id() == id) {
            preset.name = name;
        }
    }

    pub fn create_collection(&mut self, name: String) -> CollectionId {
        let id = self.next_collection;
        self.next_collection += 1;
        self.collections.push(Collection { id, name });
        id
    }

    pub fn remove_collection(&mut self, id: CollectionId) {
        if !Self::is_custom(id) {
            return;
        }
        self.collections.retain(|collection| collection.id != id);
        self.presets.retain(|preset| preset.collection != id);
        if self.current_collection == id {
            self.current_collection = COLLECTION_ALL;
        }
    }

    pub fn rename_collection(&mut self, id: CollectionId, name: String) {
        if !Self::is_custom(id) {
            return;
        }
        if let Some(collection) = self
            .collections
            .iter_mut()
            .find(|collection| collection.id == id)
        {
            collection.name = name;
        }
    }

    /// コレクションのファイル(`.cecl`)の内容を読み込み、選択する。
    ///
    /// 壊れたデータが含まれる場合は、何も追加せずに`false`を返す。
    pub fn import_collection(&mut self, data: &Value, strings: &Strings) -> bool {
        let id = self.next_collection;
        let Some((name, presets)) = (|| {
            let presets: Vec<Preset> = data
                .get("presets")?
                .as_array()?
                .iter()
                .map(|preset| Preset::from_json(id, preset, strings))
                .collect::<Option<_>>()?;
            Some((get_str(data, "name")?.to_owned(), presets))
        })() else {
            return false;
        };
        self.current_collection = self.create_collection(name);
        self.presets.extend(presets);
        true
    }

    /// コレクションのファイルの内容を作る。`file_stem`は「すべて」を書き出すときの名前に使う。
    pub fn export_collection(&self, id: CollectionId, file_stem: &str, omit_date: bool) -> Value {
        let name = if id == COLLECTION_ALL {
            file_stem
        } else {
            self.collection_name(id)
        };
        let presets: Vec<Value> = self
            .presets
            .iter()
            .filter(|preset| id == COLLECTION_ALL || preset.collection == id)
            .map(|preset| preset.to_json(omit_date))
            .collect();
        json!({ "name": name, "presets": presets })
    }

    /// `presets.json`の内容。
    pub fn to_json(&self) -> Value {
        let presets = |id: CollectionId| -> Vec<Value> {
            self.presets
                .iter()
                .filter(|preset| preset.collection == id)
                .map(|preset| preset.to_json(false))
                .collect()
        };
        let mut collections = vec![json!({ "type": "root", "presets": presets(COLLECTION_ROOT) })];
        collections.extend(
            self.collections
                .iter()
                .filter(|collection| Self::is_custom(collection.id))
                .map(|collection| {
                    json!({
                        "type": "custom",
                        "name": collection.name,
                        "presets": presets(collection.id),
                    })
                }),
        );
        json!({ "collections": collections })
    }

    /// `presets.json`の内容を読み込む。
    ///
    /// 壊れたデータがあっても読み込めるものはすべて読み込み、読み飛ばしたものがあれば`false`を返す。
    pub fn load_json(&mut self, data: &Value, strings: &Strings) -> bool {
        let Some(collections) = data.get("collections").and_then(Value::as_array) else {
            return false;
        };
        let mut complete = true;
        for collection in collections {
            let id = match get_str(collection, "type") {
                Some("root") => COLLECTION_ROOT,
                Some("custom") => {
                    let name = get_str(collection, "name").unwrap_or_default();
                    self.create_collection(name.to_owned())
                }
                _ => {
                    complete = false;
                    continue;
                }
            };
            let presets = collection.get("presets").and_then(Value::as_array);
            complete &= presets.is_some();
            for preset in presets.into_iter().flatten() {
                match Preset::from_json(id, preset, strings) {
                    Some(preset) => self.presets.push(preset),
                    None => complete = false,
                }
            }
        }
        complete
    }

    /// 設定ファイルに保存する、一覧の表示状態。
    pub fn list_to_json(&self) -> Value {
        json!({
            "collection_id": self.current_collection,
            "sort_by": self.list.sort_by.as_i32(),
            "sort_order": self.list.sort_order.as_i32(),
            "filter_info": self.list.filter.to_json(),
        })
    }

    /// 一覧の表示状態を復元する。コレクションの選択も復元するため、プリセットを読み込んだ後に呼ぶ。
    pub fn load_list_json(&mut self, data: &Value) {
        let integer = |key: &str| data.get(key).and_then(as_i64);
        if let Some(sort_by) = integer("sort_by").and_then(SortBy::from_i64) {
            self.list.sort_by = sort_by;
        }
        if let Some(sort_order) = integer("sort_order").and_then(SortOrder::from_i64) {
            self.list.sort_order = sort_order;
        }
        if let Some(filter) = data.get("filter_info").and_then(Filter::from_json) {
            self.list.filter = filter;
        }
        // 保存されていない場合は「デフォルト」を選択する
        self.set_current_collection(get_u32(data, "collection_id").unwrap_or(COLLECTION_DEFAULT));
    }
}

impl FindCurve for Presets {
    fn find(&self, id: CurveId) -> Option<CurveRef<'_>> {
        self.presets.iter().find_map(|preset| preset.curve.find(id))
    }

    fn find_mut(&mut self, id: CurveId) -> Option<CurveMut<'_>> {
        self.presets
            .iter_mut()
            .find_map(|preset| preset.curve.find_mut(id))
    }
}

/// コードの範囲から種類を判別して、カーブを作る。
fn segment_from_code(code: i32) -> Option<Segment> {
    [
        Shape::Bezier(Default::default()),
        Shape::Elastic(Elastic::default()),
        Shape::Bounce(Bounce::default()),
    ]
    .into_iter()
    .map(|shape| Segment::new(GraphBase::unit(false), shape))
    .find_map(|mut segment| segment.decode(code).then_some(segment))
}

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| duration.as_secs() as i64)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::curve::normal::NormalCurve;
    use crate::core::curve::script::ScriptCurve;
    use crate::core::types::Language;

    fn strings() -> Strings {
        Strings::load(Language::English, Language::English)
    }

    #[test]
    fn default_presets_have_the_expected_types() {
        let presets = Presets::new(&strings());
        assert_eq!(presets.presets().len(), 37);
        let name = |preset: &str| {
            let preset = presets
                .presets()
                .iter()
                .find(|item| item.name == preset)
                .unwrap();
            preset.curve().as_ref().name()
        };
        assert_eq!(name("linear"), "bezier");
        assert_eq!(name("easeInElastic"), "elastic");
        assert_eq!(name("easeOutBounce"), "bounce");
    }

    #[test]
    fn json_round_trip() {
        let strings = strings();
        let mut presets = Presets::new(&strings);
        presets.add(Curve::Normal(NormalCurve::default()), "a".into());
        let collection = presets.create_collection("自作".into());
        presets.set_current_collection(collection);
        presets.add(Curve::Script(ScriptCurve::default()), "b".into());
        let json = presets.to_json();

        let mut loaded = Presets::new(&strings);
        assert!(loaded.load_json(&json, &strings));
        loaded.load_list_json(&presets.list_to_json());
        assert_eq!(loaded.to_json(), json);
        assert_eq!(loaded.current_collection(), collection);
        assert_eq!(loaded.collection_name(collection), "自作");
        assert!(
            loaded
                .presets()
                .last()
                .unwrap()
                .curve()
                .as_ref()
                .is_locked()
        );
    }

    #[test]
    fn broken_presets_do_not_hide_the_others() {
        let strings = strings();
        let mut presets = Presets::new(&strings);
        let data = json!({ "collections": [{ "type": "root", "presets": [
            { "name": "broken" },
            { "name": "ok", "curve": { "type": "script", "script": "return 1" } },
        ]}]});
        assert!(!presets.load_json(&data, &strings));
        assert_eq!(presets.presets().last().unwrap().name, "ok");
    }

    #[test]
    fn import_is_all_or_nothing() {
        let strings = strings();
        let mut presets = Presets::new(&strings);
        let before = presets.presets().len();
        let broken = json!({ "name": "x", "presets": [{ "name": "broken" }] });
        assert!(!presets.import_collection(&broken, &strings));
        assert_eq!(presets.collections().len(), 3);

        let exported = presets.export_collection(COLLECTION_DEFAULT, "", true);
        assert!(presets.import_collection(&exported, &strings));
        assert_eq!(presets.presets().len(), before * 2);
        let imported = presets.current_collection();
        presets.remove_collection(imported);
        assert_eq!(presets.presets().len(), before);
        assert_eq!(presets.current_collection(), COLLECTION_ALL);
    }
}
