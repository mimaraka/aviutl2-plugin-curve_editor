//! 修飾キーの状態。
//!
//! コアはOSのキー状態を直接読まず、呼び出し側が取得した[`Modifiers`]を受け取る。

/// ある瞬間の修飾キーの状態。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Modifiers {
    pub shift: bool,
    pub alt: bool,
    pub ctrl: bool,
}

/// キー(の組み合わせ)の押下・解放の瞬間を検出する。
#[derive(Debug, Clone, Copy, Default)]
pub struct KeyEdge {
    current: bool,
    last: bool,
}

impl KeyEdge {
    pub fn update(&mut self, pressed: bool) {
        self.last = self.current;
        self.current = pressed;
    }

    pub fn is_pressed(self) -> bool {
        self.current
    }

    pub fn is_down(self) -> bool {
        !self.last && self.current
    }

    pub fn is_up(self) -> bool {
        self.last && !self.current
    }
}
