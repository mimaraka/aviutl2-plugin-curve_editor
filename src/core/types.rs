//! 設定やUIとのやり取りに使う列挙型。値は元のプラグインと同じ整数に対応する。

macro_rules! int_enum {
    ($(#[$meta:meta])* $name:ident { $($variant:ident = $value:literal,)* }) => {
        $(#[$meta])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        pub enum $name {
            $($variant = $value,)*
        }

        impl $name {
            pub const ALL: [$name; [$($value,)*].len()] = [$($name::$variant,)*];

            pub fn from_i64(value: i64) -> Option<Self> {
                match value {
                    $($value => Some($name::$variant),)*
                    _ => None,
                }
            }

            pub fn as_i32(self) -> i32 {
                self as i32
            }
        }
    };
}

int_enum! {
    /// 編集モード。
    EditMode {
        Normal = 0,
        Value = 1,
        Bezier = 2,
        Elastic = 3,
        Bounce = 4,
        Script = 5,
    }
}

int_enum! {
    /// 「標準」カーブを構成するセグメントの種類。
    SegmentType {
        Linear = 0,
        Bezier = 1,
        Elastic = 2,
        Bounce = 3,
    }
}

int_enum! {
    ApplyMode {
        Normal = 0,
        IgnoreMidPoint = 1,
        Interpolate = 2,
    }
}

int_enum! {
    LayoutMode {
        Vertical = 0,
        Horizontal = 1,
    }
}

int_enum! {
    Theme {
        System = 0,
        Dark = 1,
        Light = 2,
    }
}

int_enum! {
    Language {
        Automatic = 0,
        Japanese = 1,
        English = 2,
        German = 3,
        Indonesian = 4,
        Korean = 5,
        ChineseSimplified = 6,
    }
}

int_enum! {
    /// プリセットを適用したときの動作。
    PresetApplyTarget {
        NewId = 0,
        OverwriteCurrent = 1,
    }
}

int_enum! {
    SortBy {
        Null = 0,
        Name = 1,
        Date = 2,
    }
}

int_enum! {
    SortOrder {
        Asc = 0,
        Desc = 1,
    }
}

impl EditMode {
    /// カーブの種類の名前(JSONやスクリプトで使う)からモードを得る。
    pub fn from_name(name: &str) -> Option<Self> {
        Some(match name {
            "normal" => EditMode::Normal,
            "value" => EditMode::Value,
            "bezier" => EditMode::Bezier,
            "elastic" => EditMode::Elastic,
            "bounce" => EditMode::Bounce,
            "script" => EditMode::Script,
            _ => return None,
        })
    }

    /// トラックバー移動スクリプトの`getcurve()`の第1引数からモードを得る。
    pub fn from_script_number(number: i32) -> Option<Self> {
        Some(match number {
            0 => EditMode::Bezier,
            1 => EditMode::Normal,
            2 => EditMode::Value,
            3 => EditMode::Elastic,
            4 => EditMode::Bounce,
            5 => EditMode::Script,
            _ => return None,
        })
    }

    pub fn name(self) -> &'static str {
        match self {
            EditMode::Normal => "normal",
            EditMode::Value => "value",
            EditMode::Bezier => "bezier",
            EditMode::Elastic => "elastic",
            EditMode::Bounce => "bounce",
            EditMode::Script => "script",
        }
    }
}
