//! UIとネイティブのダイアログで使う文字列。
//!
//! 文字列は`resources/strings/<言語>.json`にあり、ビルド時に埋め込む。
//! WebUIには全体をそのままJSONで渡すため、キーは元のプラグインの`StringId`と同じ名前にしている。

use std::collections::HashMap;

use serde_json::{Map, Value};

use super::types::Language;

macro_rules! string_ids {
    ($($name:ident,)*) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        pub enum StringId {
            $($name,)*
        }

        impl StringId {
            pub const ALL: &'static [StringId] = &[$(StringId::$name,)*];

            pub fn key(self) -> &'static str {
                match self {
                    $(StringId::$name => stringify!($name),)*
                }
            }
        }
    };
}

string_ids! {
    ErrorLuaDLLNotFound,
    ErrorExeditNotFound,
    ErrorExeditHookFailed,
    ErrorOutOfRange,
    ErrorInvalidInput,
    ErrorCodeCopyFailed,
    ErrorDataLoadFailed,
    ErrorWebView2InitFailed,
    ErrorCommCtrlInitFailed,
    ErrorUILoadFailed,
    ErrorPresetCreateFailed,
    ErrorCollectionImportFailed,
    ErrorApplyFailed,
    WarningResetCurve,
    WarningResetAllCurves,
    WarningResetPreferences,
    WarningDeleteId,
    WarningDeleteAllIds,
    WarningRemoveModifier,
    WarningRemovePreset,
    WarningRemoveCollection,
    WarningScriptFileNotFound,
    InfoLatestVersion,
    InfoUpdateAvailable,
    InfoRestartAviutl,
    CurveTypeNormal,
    CurveTypeValue,
    CurveTypeBezier,
    CurveTypeElastic,
    CurveTypeBounce,
    CurveTypeScript,
    CurveTypeLinear,
    ApplyModeNormal,
    ApplyModeIgnoreMidPoint,
    ApplyModeInterpolate,
    TooltipButtonApply,
    TooltipButtonCopy,
    TooltipButtonRead,
    TooltipButtonSave,
    TooltipButtonUnlocked,
    TooltipButtonLocked,
    TooltipButtonReset,
    TooltipButtonFit,
    TooltipButtonOthers,
    TooltipButtonIdBack,
    TooltipButtonIdNext,
    TooltipButtonIdNew,
    TooltipButtonCurrentId,
    TooltipButtonParam,
    TooltipButtonListConfig,
    TooltipButtonCollectionAdd,
    TooltipButtonCollectionEdit,
    TooltipButtonShowHandle,
    TooltipCreatedAt,
    ThemeSystem,
    ThemeDark,
    ThemeLight,
    PreferencesCategoryGeneral,
    PreferencesCategoryAppearance,
    PreferencesCategoryBehavior,
    PreferencesCategoryEditing,
    CaptionSelectBackgroundImage,
    CaptionSelectCurve,
    ModifierTypeDiscretization,
    ModifierTypeNoise,
    ModifierTypeSineWave,
    ModifierTypeSquareWave,
    SortByNone,
    SortByName,
    SortByDate,
    SortOrderAsc,
    SortOrderDesc,
    LabelCollectionOmitDate,
    LabelCollectionSetIndent,
    LabelLoading,
    LabelSearchPresets,
    LabelSearchTracks,
    LabelApplyDnD,
    LabelReset,
    LabelNoPresets,
    LabelNoSelectedObject,
    LabelNoApplicableTrack,
    LabelNoMatchingTrack,
    CollectionNameAll,
    CollectionNameDefault,
    CollectionNameUser,
    PromptPresetName,
    PromptCurveCode,
    PromptCurveParam,
    PromptCollectionName,
    CaptionPresetCreate,
    CaptionCurveCode,
    CaptionCurveParam,
    CaptionPresetRename,
    CaptionCollectionCreate,
    CaptionCollectionRename,
    CaptionCollectionImport,
    CaptionCollectionExport,
    WordVersion,
    WordEditMode,
    WordAutomatic,
    WordImageFile,
    WordSelect,
    WordCollection,
    WordCollectionFile,
    WordType,
    WordApply,
    WordOK,
    WordCancel,
    MenuEditorCurveAddAnchor,
    MenuEditorCurveReverse,
    MenuEditorCurveModifier,
    MenuEditorCurveCopy,
    MenuEditorCurvePaste,
    MenuEditorCurveAlignHandle,
    MenuEditorCurveShowScaleX,
    MenuEditorCurveShowScaleY,
    MenuEditorCurveShowHandle,
    MenuEditorCurveShowVelocityGraph,
    MenuEditorSegmentType,
    MenuEditorSegmentReverse,
    MenuEditorSegmentModifier,
    MenuEditorPosition,
    MenuOthersPanelLayout,
    MenuOthersPanelLayoutVertical,
    MenuOthersPanelLayoutHorizontal,
    MenuOthersExtension,
    MenuOthersExtensionManage,
    MenuOthersReloadUI,
    MenuOthersPreferences,
    MenuOthersHelp,
    MenuOthersAbout,
    MenuOthersNotificationUpdateAvailable,
    MenuPresetItemRename,
    MenuPresetItemRemove,
    MenuPresetSimpleView,
    MenuCollectionAddNew,
    MenuCollectionAddImport,
    MenuCollectionAddImportCecl,
    MenuCollectionAddImportFlow,
    MenuCollectionRename,
    MenuCollectionRemove,
    MenuCollectionExport,
    MenuEditorHandleBezierRoot,
    MenuEditorHandleBezierMatchAngle,
    MenuIDJumpToFirst,
    MenuIDJumpToLast,
    MenuIDDelete,
    MenuIDDeleteAll,
    CaptionPreferences,
    PrefLabelLanguage,
    PrefLabelNotifyUpdate,
    PrefLabelTheme,
    PrefLabelCurveColor,
    PrefLabelCurveThickness,
    PrefLabelCurveResolution,
    PrefLabelShowBgImage,
    PrefLabelBgImagePath,
    PrefLabelBgImageOpacity,
    PrefLabelApplyButtonHeight,
    PrefLabelShowTrace,
    PrefLabelEnableAnimation,
    PrefLabelShowPopup,
    PrefLabelEnableHotkeys,
    PrefLabelInvertWheel,
    PrefLabelAutoCopy,
    PrefLabelAutoApply,
    PrefLabelWordWrap,
    PrefLabelPresetApplyTarget,
    PrefOptionPresetApplyNewId,
    PrefOptionPresetApplyOverwrite,
}

fn source(language: Language) -> &'static str {
    match language {
        Language::Japanese => include_str!("../../resources/strings/ja.json"),
        Language::German => include_str!("../../resources/strings/de.json"),
        Language::Indonesian => include_str!("../../resources/strings/id.json"),
        Language::Korean => include_str!("../../resources/strings/ko.json"),
        Language::ChineseSimplified => include_str!("../../resources/strings/zh-CN.json"),
        Language::Automatic | Language::English => include_str!("../../resources/strings/en.json"),
    }
}

/// 1言語分の文字列テーブル。
#[derive(Debug, Clone)]
pub struct Strings {
    table: HashMap<String, String>,
}

impl Strings {
    /// `system`は、設定が「自動」のときに使うOSの表示言語。
    pub fn load(language: Language, system: Language) -> Self {
        let language = match language {
            Language::Automatic => system,
            other => other,
        };
        Self {
            table: serde_json::from_str(source(language)).unwrap_or_default(),
        }
    }

    pub fn get(&self, id: StringId) -> &str {
        self.table.get(id.key()).map_or("", String::as_str)
    }

    /// WebUIへ渡すJSON。
    pub fn to_json(&self) -> Value {
        Value::Object(
            StringId::ALL
                .iter()
                .map(|id| (id.key().to_owned(), Value::from(self.get(*id))))
                .collect::<Map<_, _>>(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_language_has_every_key() {
        for language in Language::ALL {
            let table: HashMap<String, String> =
                serde_json::from_str(source(language)).expect("valid JSON");
            for id in StringId::ALL {
                assert!(table.contains_key(id.key()), "{language:?}: {id:?}");
            }
            assert_eq!(table.len(), StringId::ALL.len(), "{language:?}");
        }
    }

    #[test]
    fn automatic_uses_the_system_language() {
        let strings = Strings::load(Language::Automatic, Language::Japanese);
        assert_eq!(strings.get(StringId::CurveTypeBezier), "ベジェ");
        let strings = Strings::load(Language::English, Language::Japanese);
        assert_ne!(strings.get(StringId::CurveTypeBezier), "ベジェ");
    }
}
