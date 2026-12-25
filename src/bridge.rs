//! WebUIの`chrome.webview.hostObjects`から呼び出される機能。
//!
//! 名前・引数・戻り値はWebUIの`interface.ts`の定義に対応する。
//! WebView2に渡すCOMオブジェクトとの変換は、Windows固有の層で行う。

use serde_json::{Value, json};

use crate::core::curve::normal::NormalCurve;
use crate::core::curve::script::ScriptCurve;
use crate::core::curve::segment::{
    HandleSide, MoveContext, Segment, Shape, begin_move_anchor, begin_move_handle, end_move_anchor,
    end_move_handle, move_anchor, move_handle, neighbor,
};
use crate::core::curve::{CurveMut, CurveRef, FindCurve, velocity};
use crate::core::geom::Point;
use crate::core::id::CurveId;
use crate::core::keys::Modifiers;
use crate::core::preferences::{Preferences, schema_json};
use crate::core::preset::Presets;
use crate::core::strings::StringId;
use crate::core::types::{ApplyMode, EditMode, SegmentType, SortBy, SortOrder};
use crate::state::State;

/// WebUIから見えるオブジェクト。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HostObject {
    Config,
    Editor,
    Preset,
    Preferences,
    GraphEditor,
    ScriptEditor,
    GraphCurve,
    NumericCurve,
    BezierCurve,
    ElasticCurve,
    BounceCurve,
    LinearCurve,
    NormalCurve,
}

/// メンバーへのアクセスの種類。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Access {
    Call,
    Get,
    Put,
}

#[derive(Debug, Clone, PartialEq)]
pub enum HostValue {
    Empty,
    Bool(bool),
    Int(i32),
    UInt(u32),
    Real(f64),
    Text(String),
    Reals(Vec<f64>),
    Ids(Vec<CurveId>),
    Object(HostObject),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeError {
    UnknownMember,
    WrongArgumentCount,
    WrongArgumentType,
}

type Result<T = HostValue> = std::result::Result<T, BridgeError>;

const GRAPH_CURVE_MEMBERS: [&str; 11] = [
    "getAnchorStart",
    "beginMoveAnchorStart",
    "moveAnchorStart",
    "endMoveAnchorStart",
    "getAnchorEnd",
    "beginMoveAnchorEnd",
    "moveAnchorEnd",
    "endMoveAnchorEnd",
    "getPrevCurveId",
    "getNextCurveId",
    "reverse",
];

impl HostObject {
    /// `hostObjects`の直下に登録する名前。
    pub const ROOTS: [(&str, HostObject); 4] = [
        ("config", HostObject::Config),
        ("editor", HostObject::Editor),
        ("preset", HostObject::Preset),
        ("preferences", HostObject::Preferences),
    ];

    /// このオブジェクト自身のメンバーの名前。
    fn own_members(self) -> &'static [&'static str] {
        match self {
            HostObject::Config => &[
                "editMode",
                "applyMode",
                "layoutMode",
                "editModeNum",
                "applyModeNum",
                "getEditModeName",
                "getApplyModeName",
                "showXLabel",
                "showYLabel",
                "showHandle",
                "alignHandle",
                "enableHotkeys",
                "showVelocityGraph",
                "enableAnimation",
                "wordWrap",
                "invertWheel",
                "setBackgroundImage",
                "backgroundImagePath",
                "backgroundImageOpacity",
                "curveResolution",
                "curveColor",
                "curveThickness",
                "notifyUpdate",
                "separatorPos",
                "presetSize",
                "presetSimpleView",
                "applyButtonHeight",
            ],
            HostObject::Editor => &[
                "currentCurveId",
                "currentIdx",
                "getCurveIdxArrayAsJson",
                "getCurveName",
                "getCurveDispName",
                "isCurveLocked",
                "setIsCurveLocked",
                "graph",
                "script",
            ],
            HostObject::Preset => &[
                "getPresetsAsJson",
                "getCollectionsAsJson",
                "getCollectionName",
                "getFilterInfoAsJson",
                "currentCollectionId",
                "numCollections",
                "sortBy",
                "sortOrder",
            ],
            HostObject::Preferences => &[
                "getSchemaJson",
                "getValuesJson",
                "setValuesJson",
                "getDefaultValuesJson",
            ],
            HostObject::GraphEditor => &[
                "getCurveValue",
                "getCurveValueArray",
                "getCurveVelocity",
                "getCurveVelocityArray",
                "graph",
                "numeric",
                "bezier",
                "elastic",
                "bounce",
                "linear",
                "normal",
            ],
            HostObject::ScriptEditor => &[
                "getId",
                "getScript",
                "setScript",
                "idx",
                "size",
                "appendIdx",
                "popIdx",
                "isIdxMax",
            ],
            HostObject::GraphCurve | HostObject::LinearCurve => &[],
            HostObject::NumericCurve => &["encode", "decode"],
            HostObject::BezierCurve => &[
                "getId",
                "getHandleLeft",
                "beginMoveHandleLeft",
                "moveHandleLeft",
                "endMoveHandleLeft",
                "getHandleRight",
                "beginMoveHandleRight",
                "moveHandleRight",
                "endMoveHandleRight",
                "isMovingSymmetrically",
                "getParam",
            ],
            HostObject::ElasticCurve => &[
                "getId",
                "getHandleAmpLeft",
                "moveHandleAmpLeft",
                "getHandleAmpRight",
                "moveHandleAmpRight",
                "getHandleFreqDecay",
                "getHandleFreqDecayRootY",
                "moveHandleFreqDecay",
                "getParam",
            ],
            HostObject::BounceCurve => &["getId", "getHandle", "moveHandle", "getParam"],
            HostObject::NormalCurve => &[
                "getId",
                "getIdArray",
                "addCurve",
                "deleteCurve",
                "idx",
                "size",
                "appendIdx",
                "popIdx",
                "isIdxMax",
            ],
        }
    }

    /// 種類によらず、グラフのカーブに共通する操作ができるか。
    fn is_graph_curve(self) -> bool {
        matches!(
            self,
            HostObject::GraphCurve
                | HostObject::NumericCurve
                | HostObject::BezierCurve
                | HostObject::ElasticCurve
                | HostObject::BounceCurve
                | HostObject::LinearCurve
                | HostObject::NormalCurve
        )
    }

    /// 使用できるメンバーの名前。並び順は変わらないので、添字を番号として使える。
    pub fn members(self) -> impl Iterator<Item = &'static str> {
        let inherited: &[&str] = if self.is_graph_curve() {
            &GRAPH_CURVE_MEMBERS
        } else {
            &[]
        };
        self.own_members().iter().chain(inherited).copied()
    }
}

/// 引数として受け取れる型。JavaScriptの数値は整数でも実数でも渡されうる。
trait FromHost: Sized {
    fn from_host(value: &HostValue) -> Option<Self>;
}

impl FromHost for f64 {
    fn from_host(value: &HostValue) -> Option<Self> {
        match *value {
            HostValue::Real(value) => Some(value),
            HostValue::Int(value) => Some(value.into()),
            HostValue::UInt(value) => Some(value.into()),
            HostValue::Bool(value) => Some(value.into()),
            _ => None,
        }
    }
}

macro_rules! integer_from_host {
    ($type:ty) => {
        impl FromHost for $type {
            fn from_host(value: &HostValue) -> Option<Self> {
                let value = f64::from_host(value)?.round_ties_even();
                (f64::from(<$type>::MIN)..=f64::from(<$type>::MAX))
                    .contains(&value)
                    .then_some(value as $type)
            }
        }
    };
}

integer_from_host!(i32);
integer_from_host!(u32);

impl FromHost for bool {
    fn from_host(value: &HostValue) -> Option<Self> {
        match value {
            HostValue::Bool(value) => Some(*value),
            other => Some(f64::from_host(other)? != 0.),
        }
    }
}

impl FromHost for String {
    fn from_host(value: &HostValue) -> Option<Self> {
        match value {
            HostValue::Text(value) => Some(value.clone()),
            _ => None,
        }
    }
}

/// 引数の並びを、個数と型を確かめてから取り出す。
trait FromArgs: Sized {
    fn from_args(args: &[HostValue]) -> Result<Self>;
}

macro_rules! tuple_from_args {
    ($($type:ident $value:ident),*) => {
        impl<$($type: FromHost),*> FromArgs for ($($type,)*) {
            fn from_args(args: &[HostValue]) -> Result<Self> {
                let [$($value),*] = args else {
                    return Err(BridgeError::WrongArgumentCount);
                };
                Ok(($($type::from_host($value).ok_or(BridgeError::WrongArgumentType)?,)*))
            }
        }
    };
}

tuple_from_args!();
tuple_from_args!(A a);
tuple_from_args!(A a, B b);
tuple_from_args!(A a, B b, C c);
tuple_from_args!(A a, B b, C c, D d);
tuple_from_args!(A a, B b, C c, D d, E e, F f);

impl From<()> for HostValue {
    fn from((): ()) -> Self {
        HostValue::Empty
    }
}

macro_rules! into_host_value {
    ($($type:ty => $variant:ident,)*) => {
        $(impl From<$type> for HostValue {
            fn from(value: $type) -> Self {
                HostValue::$variant(value)
            }
        })*
    };
}

into_host_value! {
    bool => Bool,
    i32 => Int,
    u32 => UInt,
    f64 => Real,
    String => Text,
    Vec<f64> => Reals,
    Vec<CurveId> => Ids,
    HostObject => Object,
}

impl From<usize> for HostValue {
    fn from(value: usize) -> Self {
        HostValue::UInt(u32::try_from(value).unwrap_or(u32::MAX))
    }
}

impl From<&str> for HostValue {
    fn from(value: &str) -> Self {
        HostValue::Text(value.to_owned())
    }
}

impl From<Point> for HostValue {
    fn from(point: Point) -> Self {
        HostValue::Reals(vec![point.x, point.y])
    }
}

impl From<Value> for HostValue {
    fn from(value: Value) -> Self {
        HostValue::Text(value.to_string())
    }
}

/// 対象のカーブがない場合の戻り値。
fn or_default<T: Default + Into<HostValue>>(value: Option<T>) -> Result {
    Ok(value.unwrap_or_default().into())
}

/// 対象のカーブがない場合は空の配列を返す。
fn point_or_empty(point: Option<Point>) -> Result {
    Ok(point.map_or(HostValue::Reals(Vec::new()), Into::into))
}

/// メンバーを呼び出す。`keys`は呼び出した時点の修飾キーの状態。
pub fn invoke(
    state: &mut State,
    object: HostObject,
    access: Access,
    name: &str,
    args: &[HostValue],
    keys: Modifiers,
) -> Result {
    let ctx = MoveContext {
        keys,
        align_handle: state.config.align_handle,
    };
    let result = match object {
        HostObject::Config => config(state, access, name, args),
        HostObject::Editor => editor(state, access, name, args),
        HostObject::Preset => preset(state, access, name, args),
        HostObject::Preferences => preferences(state, access, name, args),
        HostObject::GraphEditor => graph_editor(state, access, name, args),
        HostObject::ScriptEditor => script_editor(state, access, name, args),
        HostObject::GraphCurve | HostObject::LinearCurve => Err(BridgeError::UnknownMember),
        HostObject::NumericCurve => numeric_curve(state, access, name, args),
        HostObject::BezierCurve => bezier_curve(state, access, name, args, ctx),
        HostObject::ElasticCurve => elastic_curve(state, access, name, args),
        HostObject::BounceCurve => bounce_curve(state, access, name, args),
        HostObject::NormalCurve => normal_curve(state, access, name, args),
    };
    match result {
        Err(BridgeError::UnknownMember) if object.is_graph_curve() => {
            graph_curve(state, access, name, args)
        }
        result => result,
    }
}

fn read<T: FromArgs>(args: &[HostValue]) -> Result<T> {
    T::from_args(args)
}

fn config(state: &mut State, access: Access, name: &str, args: &[HostValue]) -> Result {
    let config = &mut state.config;
    let preferences = &config.preferences;
    if access == Access::Get {
        read::<()>(args)?;
        return Ok(match name {
            "editMode" => config.edit_mode.as_i32().into(),
            "applyMode" => config.apply_mode(config.edit_mode).as_i32().into(),
            "layoutMode" => config.layout_mode.as_i32().into(),
            "editModeNum" => EditMode::ALL.len().into(),
            "applyModeNum" => ApplyMode::ALL.len().into(),
            "showXLabel" => config.show_x_label.into(),
            "showYLabel" => config.show_y_label.into(),
            "showHandle" => config.show_handle.into(),
            "alignHandle" => config.align_handle.into(),
            "enableHotkeys" => preferences.enable_hotkeys.into(),
            "showVelocityGraph" => config.show_velocity_graph.into(),
            "enableAnimation" => preferences.enable_animation.into(),
            "wordWrap" => preferences.word_wrap.into(),
            "invertWheel" => preferences.invert_wheel.into(),
            "setBackgroundImage" => preferences.show_bg_image.into(),
            "backgroundImagePath" => preferences.bg_image_path.as_str().into(),
            "backgroundImageOpacity" => f64::from(preferences.bg_image_opacity).into(),
            "curveResolution" => preferences.curve_resolution.into(),
            "curveColor" => preferences.curve_color_css().into(),
            "curveThickness" => f64::from(preferences.curve_thickness).into(),
            "notifyUpdate" => preferences.notify_update.into(),
            "separatorPos" => config.separator_pos.into(),
            "presetSize" => config.preset_size.into(),
            "presetSimpleView" => config.preset_simple_view.into(),
            "applyButtonHeight" => preferences.apply_button_height.into(),
            _ => return Err(BridgeError::UnknownMember),
        });
    }
    match (access, name) {
        (Access::Put, "editMode") => {
            let (mode,): (i32,) = read(args)?;
            if let Some(mode) = EditMode::from_i64(mode.into()) {
                config.edit_mode = mode;
            }
        }
        (Access::Put, "applyMode") => {
            let (mode,): (i32,) = read(args)?;
            if let Some(mode) = ApplyMode::from_i64(mode.into()) {
                config.set_apply_mode(config.edit_mode, mode);
            }
        }
        (Access::Put, "showHandle") => (config.show_handle,) = read(args)?,
        (Access::Put, "alignHandle") => (config.align_handle,) = read(args)?,
        (Access::Put, "separatorPos") => {
            let (value,) = read(args)?;
            config.set_separator_pos(value);
        }
        (Access::Put, "presetSize") => {
            let (value,) = read(args)?;
            config.set_preset_size(value);
        }
        (Access::Put, "presetSimpleView") => (config.preset_simple_view,) = read(args)?,
        (Access::Call, "getEditModeName") => {
            let (mode,): (i32,) = read(args)?;
            let name = EditMode::from_i64(mode.into()).map(|mode| match mode {
                EditMode::Normal => StringId::CurveTypeNormal,
                EditMode::Value => StringId::CurveTypeValue,
                EditMode::Bezier => StringId::CurveTypeBezier,
                EditMode::Elastic => StringId::CurveTypeElastic,
                EditMode::Bounce => StringId::CurveTypeBounce,
                EditMode::Script => StringId::CurveTypeScript,
            });
            return or_default(name.map(|name| state.strings.get(name).to_owned()));
        }
        (Access::Call, "getApplyModeName") => {
            let (mode,): (i32,) = read(args)?;
            let name = ApplyMode::from_i64(mode.into()).map(|mode| match mode {
                ApplyMode::Normal => StringId::ApplyModeNormal,
                ApplyMode::IgnoreMidPoint => StringId::ApplyModeIgnoreMidPoint,
                ApplyMode::Interpolate => StringId::ApplyModeInterpolate,
            });
            return or_default(name.map(|name| state.strings.get(name).to_owned()));
        }
        _ => return Err(BridgeError::UnknownMember),
    }
    Ok(HostValue::Empty)
}

fn editor(state: &mut State, access: Access, name: &str, args: &[HostValue]) -> Result {
    let mode = state.config.edit_mode;
    match (access, name) {
        (Access::Get, "currentCurveId") => {
            read::<()>(args)?;
            Ok(state.editor.curve_id(mode).into())
        }
        (Access::Get, "currentIdx") => {
            read::<()>(args)?;
            Ok(state.editor.index(mode).into())
        }
        (Access::Get, "graph") => {
            read::<()>(args)?;
            Ok(HostObject::GraphEditor.into())
        }
        (Access::Get, "script") => {
            read::<()>(args)?;
            Ok(HostObject::ScriptEditor.into())
        }
        (Access::Call, "getCurveIdxArrayAsJson") => {
            read::<()>(args)?;
            let ids: Vec<CurveId> = match mode {
                EditMode::Normal => ids(state.editor.normal.curves(), |curve| curve.base.id()),
                EditMode::Script => ids(state.editor.script.curves(), ScriptCurve::id),
                _ => Vec::new(),
            };
            let ids = ids.iter().enumerate();
            Ok(ids
                .map(|(idx, id)| json!({ "idx": idx, "id": id }))
                .collect::<Value>()
                .into())
        }
        (Access::Call, "getCurveName") => {
            let (id,) = read(args)?;
            or_default(state.find(id).map(|curve| curve.name().to_owned()))
        }
        (Access::Call, "getCurveDispName") => {
            let (id,) = read(args)?;
            let label = state.find(id).map(CurveRef::label);
            or_default(label.map(|label| state.strings.get(label).to_owned()))
        }
        (Access::Call, "isCurveLocked") => {
            let (id,) = read(args)?;
            or_default(state.find(id).map(CurveRef::is_locked))
        }
        (Access::Call, "setIsCurveLocked") => {
            let (id, locked) = read(args)?;
            if let Some(curve) = state.find_mut(id) {
                curve.set_locked(locked);
            }
            Ok(HostValue::Empty)
        }
        _ => Err(BridgeError::UnknownMember),
    }
}

fn ids<T>(curves: &[T], id: impl Fn(&T) -> CurveId) -> Vec<CurveId> {
    curves.iter().map(id).collect()
}

fn preset(state: &mut State, access: Access, name: &str, args: &[HostValue]) -> Result {
    let presets = &mut state.presets;
    match (access, name) {
        (Access::Call, "getPresetsAsJson") => {
            read::<()>(args)?;
            Ok(presets
                .presets()
                .iter()
                .map(|preset| {
                    json!({
                        "id": preset.id(),
                        "collectionId": preset.collection,
                        "name": preset.name,
                        "date": preset.date,
                    })
                })
                .collect::<Value>()
                .into())
        }
        (Access::Call, "getCollectionsAsJson") => {
            read::<()>(args)?;
            Ok(presets
                .collections()
                .iter()
                .map(|collection| json!({ "id": collection.id, "name": collection.name }))
                .collect::<Value>()
                .into())
        }
        (Access::Call, "getCollectionName") => {
            let (id,) = read(args)?;
            Ok(presets.collection_name(id).into())
        }
        (Access::Call, "getFilterInfoAsJson") => {
            read::<()>(args)?;
            Ok(presets.list.filter.to_json().into())
        }
        (Access::Get, "currentCollectionId") => {
            read::<()>(args)?;
            Ok(presets.current_collection().into())
        }
        (Access::Put, "currentCollectionId") => {
            let (id,) = read(args)?;
            Presets::set_current_collection(presets, id);
            Ok(HostValue::Empty)
        }
        (Access::Get, "numCollections") => {
            read::<()>(args)?;
            Ok(presets.collections().len().into())
        }
        (Access::Get, "sortBy") => {
            read::<()>(args)?;
            Ok(match presets.list.sort_by {
                SortBy::Null => "Null",
                SortBy::Name => "Name",
                SortBy::Date => "Date",
            }
            .into())
        }
        (Access::Get, "sortOrder") => {
            read::<()>(args)?;
            Ok(match presets.list.sort_order {
                SortOrder::Asc => "Asc",
                SortOrder::Desc => "Desc",
            }
            .into())
        }
        _ => Err(BridgeError::UnknownMember),
    }
}

fn preferences(state: &mut State, access: Access, name: &str, args: &[HostValue]) -> Result {
    if access != Access::Call {
        return Err(BridgeError::UnknownMember);
    }
    match name {
        "getSchemaJson" => {
            read::<()>(args)?;
            Ok(schema_json(&state.strings).into())
        }
        "getValuesJson" => {
            read::<()>(args)?;
            Ok(state.config.preferences.to_json().into())
        }
        "setValuesJson" => {
            let (values,): (String,) = read(args)?;
            if let Ok(values) = serde_json::from_str(&values) {
                state.config.preferences.apply_json(&values);
            }
            Ok(HostValue::Empty)
        }
        "getDefaultValuesJson" => {
            read::<()>(args)?;
            Ok(Preferences::default().to_json().into())
        }
        _ => Err(BridgeError::UnknownMember),
    }
}

fn graph_editor(state: &mut State, access: Access, name: &str, args: &[HostValue]) -> Result {
    if access == Access::Get {
        read::<()>(args)?;
        return Ok(match name {
            "graph" => HostObject::GraphCurve,
            "numeric" => HostObject::NumericCurve,
            "bezier" => HostObject::BezierCurve,
            "elastic" => HostObject::ElasticCurve,
            "bounce" => HostObject::BounceCurve,
            "linear" => HostObject::LinearCurve,
            "normal" => HostObject::NormalCurve,
            _ => return Err(BridgeError::UnknownMember),
        }
        .into());
    }
    if access != Access::Call {
        return Err(BridgeError::UnknownMember);
    }
    type Sample = fn(CurveRef<'_>, f64, f64, f64) -> f64;
    let value: Sample = |curve, x, start, end| curve.graph_value(x, start, end).unwrap_or(0.);
    let slope: Sample =
        |curve, x, start, end| velocity(|x| curve.graph_value(x, start, end).unwrap_or(0.), x);
    match name {
        "getCurveValue" | "getCurveVelocity" => {
            let (mode, x, start, end): (i32, f64, f64, f64) = read(args)?;
            let sample = if name == "getCurveValue" {
                value
            } else {
                slope
            };
            let mode = EditMode::from_i64(mode.into());
            or_default(mode.map(|mode| sample(state.editor.curve(mode), x, start, end)))
        }
        "getCurveValueArray" | "getCurveVelocityArray" => {
            let (id, start_x, start_y, end_x, end_y, n): (u32, f64, f64, f64, f64, u32) =
                read(args)?;
            let sample = if name == "getCurveValueArray" {
                value
            } else {
                slope
            };
            let Some(curve) = state.find(id).filter(|curve| curve.graph().is_some()) else {
                return Ok(HostValue::Reals(Vec::new()));
            };
            let values = (0..n).map(|i| {
                let x = if n <= 1 {
                    start_x
                } else {
                    start_x + (end_x - start_x) * f64::from(i) / f64::from(n - 1)
                };
                sample(curve, x, start_y, end_y)
            });
            Ok(values.collect::<Vec<f64>>().into())
        }
        _ => Err(BridgeError::UnknownMember),
    }
}

fn script_editor(state: &mut State, access: Access, name: &str, args: &[HostValue]) -> Result {
    if let Some(result) = indexed_curves(state, EditMode::Script, access, name, args) {
        return result;
    }
    match (access, name) {
        (Access::Call, "getScript") => {
            let (id,) = read(args)?;
            or_default(match state.find(id) {
                Some(CurveRef::Script(curve)) => Some(curve.script().to_owned()),
                _ => None,
            })
        }
        (Access::Call, "setScript") => {
            let (id, script) = read(args)?;
            if let Some(CurveMut::Script(curve)) = state.find_mut(id) {
                curve.set_script(script);
            }
            Ok(HostValue::Empty)
        }
        _ => Err(BridgeError::UnknownMember),
    }
}

/// 番号で切り替えるカーブに共通するメンバー。
fn indexed_curves(
    state: &mut State,
    mode: EditMode,
    access: Access,
    name: &str,
    args: &[HostValue],
) -> Option<Result> {
    let editor = &mut state.editor;
    let mut run = || -> Result {
        Ok(match (access, name) {
            (Access::Call, "getId") => {
                let (index,): (u32,) = read(args)?;
                let index = index as usize;
                match mode {
                    EditMode::Script => editor.script.get(index).map_or(0, ScriptCurve::id),
                    _ => editor.normal.get(index).map_or(0, |curve| curve.base.id()),
                }
                .into()
            }
            (Access::Get, "idx") => {
                read::<()>(args)?;
                editor.index(mode).into()
            }
            (Access::Put, "idx") => {
                let (index,): (i32,) = read(args)?;
                if let Ok(index) = usize::try_from(index) {
                    editor.set_index(mode, index);
                }
                HostValue::Empty
            }
            (Access::Get, "size") => {
                read::<()>(args)?;
                match mode {
                    EditMode::Script => editor.script.len(),
                    _ => editor.normal.len(),
                }
                .into()
            }
            (Access::Call, "appendIdx") => {
                read::<()>(args)?;
                match mode {
                    EditMode::Script => editor.script.push(ScriptCurve::default()),
                    _ => editor.normal.push(NormalCurve::default()),
                }
                HostValue::Empty
            }
            (Access::Call, "popIdx") => {
                read::<()>(args)?;
                editor.pop(mode);
                HostValue::Empty
            }
            (Access::Get, "isIdxMax") => {
                read::<()>(args)?;
                match mode {
                    EditMode::Script => editor.script.is_max(),
                    _ => editor.normal.is_max(),
                }
                .into()
            }
            _ => return Err(BridgeError::UnknownMember),
        })
    };
    match run() {
        Err(BridgeError::UnknownMember) => None,
        result => Some(result),
    }
}

fn segment(state: &State, id: CurveId) -> Option<&Segment> {
    match state.find(id)? {
        CurveRef::Segment(chain, index) => Some(&chain[index]),
        _ => None,
    }
}

fn segment_mut(state: &mut State, id: CurveId) -> Option<(&mut [Segment], usize)> {
    match state.find_mut(id)? {
        CurveMut::Segment(chain, index) => Some((chain, index)),
        _ => None,
    }
}

fn graph_curve(state: &mut State, access: Access, name: &str, args: &[HostValue]) -> Result {
    if access != Access::Call {
        return Err(BridgeError::UnknownMember);
    }
    let side = if name.ends_with("Start") || name == "getPrevCurveId" {
        HandleSide::Left
    } else {
        HandleSide::Right
    };
    match name {
        "getAnchorStart" | "getAnchorEnd" => {
            let (id,) = read(args)?;
            let curve = state.find(id);
            point_or_empty(curve.and_then(|curve| {
                curve.graph().map(|base| match side {
                    HandleSide::Left => base.start,
                    HandleSide::Right => base.end,
                })
            }))
        }
        "beginMoveAnchorStart" | "beginMoveAnchorEnd" => {
            let (id,) = read(args)?;
            if let Some((chain, index)) = segment_mut(state, id) {
                begin_move_anchor(chain, index, side);
            }
            Ok(HostValue::Empty)
        }
        "moveAnchorStart" | "moveAnchorEnd" => {
            let (id, x, y) = read(args)?;
            if let Some((chain, index)) = segment_mut(state, id) {
                move_anchor(chain, index, side, Point::new(x, y));
            }
            Ok(HostValue::Empty)
        }
        "endMoveAnchorStart" | "endMoveAnchorEnd" => {
            let (id,) = read(args)?;
            if let Some((chain, index)) = segment_mut(state, id) {
                end_move_anchor(chain, index, side);
            }
            Ok(HostValue::Empty)
        }
        "getPrevCurveId" | "getNextCurveId" => {
            let (id,) = read(args)?;
            or_default(match state.find(id) {
                Some(CurveRef::Segment(chain, index)) => {
                    neighbor(chain, index, side).map(|index| chain[index].id())
                }
                _ => None,
            })
        }
        "reverse" => {
            let (id,) = read(args)?;
            if let Some(curve) = state.find_mut(id) {
                reverse(curve);
            }
            Ok(HostValue::Empty)
        }
        _ => Err(BridgeError::UnknownMember),
    }
}

/// グラフのカーブを180度回転する。
pub fn reverse(curve: CurveMut<'_>) {
    match curve {
        CurveMut::Normal(curve) => curve.reverse(),
        CurveMut::Segment(chain, index) => chain[index].reverse(false),
        CurveMut::Value(_) | CurveMut::Script(_) => {}
    }
}

fn numeric_curve(state: &mut State, access: Access, name: &str, args: &[HostValue]) -> Result {
    match (access, name) {
        (Access::Call, "encode") => {
            let (id,) = read(args)?;
            or_default(segment(state, id).and_then(Segment::encode))
        }
        (Access::Call, "decode") => {
            let (id, code) = read(args)?;
            let curve = segment_mut(state, id);
            or_default(curve.map(|(chain, index)| chain[index].decode(code)))
        }
        _ => Err(BridgeError::UnknownMember),
    }
}

/// `getParam`の結果。小数点以下2桁で表示する。
fn param(state: &State, args: &[HostValue], segment_type: SegmentType) -> Result {
    let (id,) = read(args)?;
    or_default(
        segment(state, id)
            .filter(|segment| segment.segment_type() == segment_type)
            .map(|segment| segment.params_string(2)),
    )
}

/// `getId`の結果。引数が真なら、選択ダイアログ用の一時的なカーブを返す。
fn numeric_curve_id(
    state: &State,
    args: &[HostValue],
    mode: EditMode,
    segment_type: SegmentType,
) -> Result {
    let (is_dialog,) = read(args)?;
    Ok(if is_dialog {
        state.dialog_curve_id(segment_type)
    } else {
        state.editor.curve_id(mode)
    }
    .into())
}

fn bezier_curve(
    state: &mut State,
    access: Access,
    name: &str,
    args: &[HostValue],
    ctx: MoveContext,
) -> Result {
    if access != Access::Call {
        return Err(BridgeError::UnknownMember);
    }
    let side = if name.ends_with("Left") {
        HandleSide::Left
    } else {
        HandleSide::Right
    };
    match name {
        "getId" => numeric_curve_id(state, args, EditMode::Bezier, SegmentType::Bezier),
        "getHandleLeft" | "getHandleRight" => {
            let (id,) = read(args)?;
            point_or_empty(segment(state, id).and_then(|segment| segment.handle(side)))
        }
        "beginMoveHandleLeft" | "beginMoveHandleRight" => {
            let (id, scale_x, scale_y) = read(args)?;
            if let Some((chain, index)) = segment_mut(state, id) {
                begin_move_handle(chain, index, side, Point::new(scale_x, scale_y), ctx);
            }
            Ok(HostValue::Empty)
        }
        "moveHandleLeft" | "moveHandleRight" => {
            let (id, x, y, keep_angle) = read(args)?;
            if let Some((chain, index)) = segment_mut(state, id) {
                move_handle(chain, index, side, Point::new(x, y), keep_angle, ctx);
            }
            Ok(HostValue::Empty)
        }
        "endMoveHandleLeft" | "endMoveHandleRight" => {
            let (id,) = read(args)?;
            if let Some((chain, index)) = segment_mut(state, id) {
                end_move_handle(chain, index, side);
            }
            Ok(HostValue::Empty)
        }
        "isMovingSymmetrically" => {
            let (id,) = read(args)?;
            or_default(segment(state, id).map(Segment::is_moving_symmetrically))
        }
        "getParam" => param(state, args, SegmentType::Bezier),
        _ => Err(BridgeError::UnknownMember),
    }
}

fn elastic_curve(state: &mut State, access: Access, name: &str, args: &[HostValue]) -> Result {
    if access != Access::Call {
        return Err(BridgeError::UnknownMember);
    }
    let handle = |state: &State, id, handle| elastic_handle(segment(state, id)?, handle);
    match name {
        "getId" => numeric_curve_id(state, args, EditMode::Elastic, SegmentType::Elastic),
        "getHandleAmpLeft" => {
            let (id,) = read(args)?;
            point_or_empty(handle(state, id, ElasticHandle::AmpLeft))
        }
        "getHandleAmpRight" => {
            let (id,) = read(args)?;
            point_or_empty(handle(state, id, ElasticHandle::AmpRight))
        }
        "getHandleFreqDecay" => {
            let (id,) = read(args)?;
            point_or_empty(handle(state, id, ElasticHandle::FreqDecay))
        }
        "getHandleFreqDecayRootY" => {
            let (id,) = read(args)?;
            or_default(segment(state, id).and_then(|segment| match &segment.shape {
                Shape::Elastic(elastic) => Some(elastic.freq_decay_root_y(&segment.base)),
                _ => None,
            }))
        }
        "moveHandleAmpLeft" | "moveHandleAmpRight" => {
            let (id, y) = read(args)?;
            if let Some((chain, index)) = segment_mut(state, id) {
                let pos = Point::new(0., y);
                set_elastic_handle(&mut chain[index], ElasticHandle::AmpLeft, pos);
            }
            Ok(HostValue::Empty)
        }
        "moveHandleFreqDecay" => {
            let (id, x, y) = read(args)?;
            if let Some((chain, index)) = segment_mut(state, id) {
                let pos = Point::new(x, y);
                set_elastic_handle(&mut chain[index], ElasticHandle::FreqDecay, pos);
            }
            Ok(HostValue::Empty)
        }
        "getParam" => param(state, args, SegmentType::Elastic),
        _ => Err(BridgeError::UnknownMember),
    }
}

/// 振動カーブのハンドル。振幅のハンドルは左右に1つずつあり、連動する。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ElasticHandle {
    AmpLeft,
    AmpRight,
    FreqDecay,
}

pub fn elastic_handle(segment: &Segment, handle: ElasticHandle) -> Option<Point> {
    let base = &segment.base;
    let Shape::Elastic(elastic) = &segment.shape else {
        return None;
    };
    Some(match handle {
        ElasticHandle::AmpLeft => Point::new(base.start.x, elastic.amp_handle_y(base)),
        ElasticHandle::AmpRight => Point::new(base.end.x, elastic.amp_handle_y(base)),
        ElasticHandle::FreqDecay => elastic.freq_decay_handle(base),
    })
}

/// ハンドルを動かす。振幅のハンドルではX座標は使わない。
pub fn set_elastic_handle(segment: &mut Segment, handle: ElasticHandle, pos: Point) {
    let base = &segment.base;
    if base.locked {
        return;
    }
    if let Shape::Elastic(elastic) = &mut segment.shape {
        match handle {
            ElasticHandle::AmpLeft | ElasticHandle::AmpRight => elastic.set_amp_handle(base, pos.y),
            ElasticHandle::FreqDecay => elastic.set_freq_decay_handle(base, pos),
        }
    }
}

fn bounce_curve(state: &mut State, access: Access, name: &str, args: &[HostValue]) -> Result {
    if access != Access::Call {
        return Err(BridgeError::UnknownMember);
    }
    match name {
        "getId" => numeric_curve_id(state, args, EditMode::Bounce, SegmentType::Bounce),
        "getHandle" => {
            let (id,) = read(args)?;
            point_or_empty(segment(state, id).and_then(bounce_handle))
        }
        "moveHandle" => {
            let (id, x, y) = read(args)?;
            if let Some((chain, index)) = segment_mut(state, id) {
                set_bounce_handle(&mut chain[index], Point::new(x, y));
            }
            Ok(HostValue::Empty)
        }
        "getParam" => param(state, args, SegmentType::Bounce),
        _ => Err(BridgeError::UnknownMember),
    }
}

pub fn bounce_handle(segment: &Segment) -> Option<Point> {
    match &segment.shape {
        Shape::Bounce(bounce) => Some(bounce.handle(&segment.base)),
        _ => None,
    }
}

pub fn set_bounce_handle(segment: &mut Segment, pos: Point) {
    if segment.base.locked {
        return;
    }
    if let Shape::Bounce(bounce) = &mut segment.shape {
        bounce.set_handle(&segment.base, pos);
    }
}

fn normal_curve(state: &mut State, access: Access, name: &str, args: &[HostValue]) -> Result {
    if let Some(result) = indexed_curves(state, EditMode::Normal, access, name, args) {
        return result;
    }
    match (access, name) {
        (Access::Call, "getIdArray") => {
            let (id,) = read(args)?;
            let ids = match state.find(id) {
                Some(CurveRef::Normal(curve)) => ids(curve.segments(), Segment::id),
                _ => Vec::new(),
            };
            Ok(ids.into())
        }
        (Access::Call, "addCurve") => {
            let (id, x, y, scale_x) = read(args)?;
            if let Some(CurveMut::Normal(curve)) = state.find_mut(id) {
                curve.add_anchor(Point::new(x, y), scale_x);
            }
            Ok(HostValue::Empty)
        }
        (Access::Call, "deleteCurve") => {
            let (id, segment_id) = read(args)?;
            if let Some(CurveMut::Normal(curve)) = state.find_mut(id) {
                curve.remove_segment(segment_id);
            }
            Ok(HostValue::Empty)
        }
        _ => Err(BridgeError::UnknownMember),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::types::Language;

    fn state() -> State {
        State::new(Language::English)
    }

    fn call(state: &mut State, object: HostObject, name: &str, args: &[HostValue]) -> Result {
        invoke(
            state,
            object,
            Access::Call,
            name,
            args,
            Modifiers::default(),
        )
    }

    fn get(state: &mut State, object: HostObject, name: &str) -> HostValue {
        invoke(state, object, Access::Get, name, &[], Modifiers::default()).unwrap()
    }

    fn put(state: &mut State, object: HostObject, name: &str, value: HostValue) {
        invoke(
            state,
            object,
            Access::Put,
            name,
            &[value],
            Modifiers::default(),
        )
        .unwrap();
    }

    const OBJECTS: [(HostObject, &str); 13] = [
        (HostObject::Config, "ConfigHostObject"),
        (HostObject::Editor, "EditorHostObject"),
        (HostObject::Preset, "PresetHostObject"),
        (HostObject::Preferences, "PreferencesHostObject"),
        (HostObject::GraphEditor, "GraphEditorHostObject"),
        (HostObject::ScriptEditor, "ScriptEditorHostObject"),
        (HostObject::GraphCurve, "GraphCurveHostObject"),
        (HostObject::NumericCurve, "NumericGraphCurveHostObject"),
        (HostObject::BezierCurve, "BezierCurveHostObject"),
        (HostObject::ElasticCurve, "ElasticCurveHostObject"),
        (HostObject::BounceCurve, "BounceCurveHostObject"),
        (HostObject::LinearCurve, "GraphCurveHostObject"),
        (HostObject::NormalCurve, "NormalCurveHostObject"),
    ];

    /// `members`に並べた名前には、すべて実装がある。
    #[test]
    fn every_listed_member_exists() {
        let mut state = state();
        for (object, _) in OBJECTS {
            for name in object.members() {
                let exists = [Access::Call, Access::Get, Access::Put]
                    .into_iter()
                    .any(|access| {
                        // 引数の型が合わなくても、名前が見つかればよい
                        let args = [HostValue::Empty];
                        let result = invoke(
                            &mut state,
                            object,
                            access,
                            name,
                            &args,
                            Modifiers::default(),
                        );
                        result != Err(BridgeError::UnknownMember)
                    });
                assert!(exists, "{object:?}.{name}");
            }
        }
    }

    /// WebUIの型定義にあるメンバーは、すべて同じ使い方で呼び出せる。
    #[test]
    fn matches_the_interface_of_the_ui() {
        let source = include_str!("../ui/src/interface.ts");
        let mut state = state();
        for (object, interface) in OBJECTS {
            let start = source.find(&format!("interface {interface} {{")).unwrap();
            let body = &source[start..];
            let body = &body[body.find('{').unwrap() + 1..body.find('}').unwrap()];
            for line in body.lines().map(str::trim).filter(|line| !line.is_empty()) {
                let (name, ty) = line.split_once(':').unwrap();
                assert!(
                    object.members().any(|member| member == name),
                    "{interface}.{name}"
                );
                let is_method = ty.contains("=>");
                let access = if is_method { Access::Call } else { Access::Get };
                let args: Vec<HostValue> = if is_method {
                    let params = ty.split_once('(').unwrap().1.split_once(')').unwrap().0;
                    params
                        .split(',')
                        .filter(|param| !param.trim().is_empty())
                        .map(|param| match param.split_once(':').unwrap().1.trim() {
                            "number" => HostValue::Int(0),
                            "boolean" => HostValue::Bool(false),
                            "string" => HostValue::Text("{}".into()),
                            other => panic!("unexpected type {other}"),
                        })
                        .collect()
                } else {
                    Vec::new()
                };
                let result = invoke(
                    &mut state,
                    object,
                    access,
                    name,
                    &args,
                    Modifiers::default(),
                );
                assert!(result.is_ok(), "{interface}.{name}: {result:?}");
            }
        }
    }

    #[test]
    fn arguments_are_converted() {
        let mut state = state();
        let config = HostObject::Config;
        put(&mut state, config, "editMode", HostValue::Real(2.));
        assert_eq!(get(&mut state, config, "editMode"), HostValue::Int(2));
        put(&mut state, config, "editMode", HostValue::Int(99));
        assert_eq!(get(&mut state, config, "editMode"), HostValue::Int(2));
        put(&mut state, config, "separatorPos", HostValue::Int(1));
        assert_eq!(get(&mut state, config, "separatorPos"), HostValue::Real(1.));
        let result = call(&mut state, config, "getEditModeName", &[]);
        assert_eq!(result, Err(BridgeError::WrongArgumentCount));
        let result = call(&mut state, config, "getEditModeName", &["x".into()]);
        assert_eq!(result, Err(BridgeError::WrongArgumentType));
    }

    #[test]
    fn edits_a_normal_curve() {
        let mut state = state();
        let normal = HostObject::NormalCurve;
        let HostValue::UInt(id) = get(&mut state, HostObject::Editor, "currentCurveId") else {
            panic!();
        };
        let args = [id.into(), 0.5.into(), 0.25.into(), 100_i32.into()];
        call(&mut state, normal, "addCurve", &args).unwrap();
        let Ok(HostValue::Ids(ids)) = call(&mut state, normal, "getIdArray", &[id.into()]) else {
            panic!();
        };
        assert_eq!(ids.len(), 2);
        let graph = HostObject::GraphCurve;
        let end = call(&mut state, graph, "getAnchorEnd", &[ids[0].into()]);
        assert_eq!(end, Ok(HostValue::Reals(vec![0.5, 0.25])));
        let next = call(&mut state, graph, "getNextCurveId", &[ids[0].into()]);
        assert_eq!(next, Ok(ids[1].into()));
        let next = call(&mut state, graph, "getNextCurveId", &[ids[1].into()]);
        assert_eq!(next, Ok(0_u32.into()));

        let args: [HostValue; 6] = [
            id.into(),
            0_i32.into(),
            0_i32.into(),
            1_i32.into(),
            1_i32.into(),
            3_i32.into(),
        ];
        let Ok(HostValue::Reals(values)) = call(
            &mut state,
            HostObject::GraphEditor,
            "getCurveValueArray",
            &args,
        ) else {
            panic!();
        };
        assert_eq!(values.len(), 3);
        assert!((values[1] - 0.25).abs() < 1e-9);

        call(
            &mut state,
            normal,
            "deleteCurve",
            &[id.into(), ids[1].into()],
        )
        .unwrap();
        let ids = call(&mut state, normal, "getIdArray", &[id.into()]);
        assert_eq!(
            ids,
            Ok(HostValue::Ids(vec![match ids {
                Ok(HostValue::Ids(ref ids)) => ids[0],
                _ => panic!(),
            }]))
        );
    }

    #[test]
    fn locked_curves_do_not_change() {
        let mut state = state();
        for (object, name, args) in [
            (
                HostObject::ElasticCurve,
                "moveHandleFreqDecay",
                vec![0.3, 0.2],
            ),
            (HostObject::BounceCurve, "moveHandle", vec![0.3, 0.2]),
        ] {
            let Ok(id) = call(&mut state, object, "getId", &[false.into()]) else {
                panic!();
            };
            let mut all_args = vec![id.clone()];
            all_args.extend(args.into_iter().map(HostValue::Real));
            let encode = |state: &mut State| {
                call(
                    state,
                    HostObject::NumericCurve,
                    "encode",
                    std::slice::from_ref(&id),
                )
            };
            let lock = |state: &mut State, locked: bool| {
                let args = [id.clone(), locked.into()];
                call(state, HostObject::Editor, "setIsCurveLocked", &args).unwrap();
            };
            let before = encode(&mut state);
            lock(&mut state, true);
            call(&mut state, object, name, &all_args).unwrap();
            assert_eq!(encode(&mut state), before);
            lock(&mut state, false);
            call(&mut state, object, name, &all_args).unwrap();
            assert_ne!(encode(&mut state), before);
        }
    }

    #[test]
    fn dialog_curves_are_separate() {
        let mut state = state();
        for object in [
            HostObject::BezierCurve,
            HostObject::ElasticCurve,
            HostObject::BounceCurve,
        ] {
            let main = call(&mut state, object, "getId", &[false.into()]).unwrap();
            let dialog = call(&mut state, object, "getId", &[true.into()]).unwrap();
            assert_ne!(main, dialog);
            assert_ne!(dialog, HostValue::UInt(0));
            assert_ne!(
                call(&mut state, object, "getParam", &[dialog]).unwrap(),
                "".into()
            );
        }
    }
}
