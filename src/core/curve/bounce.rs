//! バウンスカーブの計算と、コード(整数値)との相互変換。

use super::base::GraphBase;
use crate::core::geom::{Point, clamp, real_in_range};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bounce {
    /// 反発係数。
    pub cor: f64,
    pub period: f64,
    pub reversed: bool,
}

impl Default for Bounce {
    fn default() -> Self {
        Self {
            cor: 0.6,
            period: 0.5,
            reversed: false,
        }
    }
}

impl Bounce {
    pub fn value(&self, base: &GraphBase, progress: f64) -> f64 {
        let mut progress = base.relative_progress(progress);
        if self.reversed {
            progress = 1. - progress;
        }
        let mut ret = self.fall(progress);
        if self.reversed {
            ret = -1. - ret;
        }
        base.end.y + base.height() * ret
    }

    /// 始値-1、終値0の跳ね返り。
    fn fall(&self, progress: f64) -> f64 {
        let (cor, period) = (self.cor, self.period);
        // 何回目の跳ね返りか
        let count = |t: f64| (((cor - 1.) * t + 1.).ln() / cor.ln()).floor();
        let arc = |t: f64| {
            t + 0.5 + 1. / (cor - 1.) - (cor + 1.) * cor.powf(count(t + 0.5)) / (2. * cor - 2.)
        };
        let t = progress / period;
        let position = 4. * arc(t) * arc(t) - cor.powf(2. * count(t + 0.5));

        // 跳ね返りが収まる位置
        let limit = period * (1. / (1. - cor) - 0.5);
        let end = if limit > 1. {
            let n = ((1. + (cor - 1.) * (1. / period + 0.5)).ln() / cor.ln()) as i32;
            period * ((cor.powf(f64::from(n)) - 1.) / (cor - 1.) - 0.5)
        } else {
            limit
        };
        if progress < end { position } else { 0. }
    }

    pub fn handle(&self, base: &GraphBase) -> Point {
        let mut x = clamp(self.period * (self.cor + 1.) * 0.5, 0., 1.);
        let mut y = clamp(1. - self.cor * self.cor, 0., 1.);
        if self.reversed {
            x = 1. - x;
            y = 1. - y;
        }
        Point::new(
            base.start.x + base.width() * x,
            base.start.y + base.height() * y,
        )
    }

    pub fn set_handle(&mut self, base: &GraphBase, pos: Point) {
        let mut x = clamp((pos.x - base.start.x) / base.width(), 0., 1.);
        let mut y = clamp((pos.y - base.start.y) / base.height(), 0., 1.);
        if self.reversed {
            x = 1. - x;
            y = 1. - y;
        }
        self.cor = (1. - clamp(y, 0.001, 1.)).sqrt();
        self.period = 2. * clamp(x, 0.001, 1.) / (self.cor + 1.);
    }

    pub fn encode(&self) -> i32 {
        let x = (self.period * (self.cor + 1.) * 0.5 * 1000.) as i32;
        let y = ((1. - self.cor * self.cor) * 1000.) as i32;
        let code = y + 1001 * x + 10211202;
        if self.reversed { -code } else { code }
    }

    /// 範囲は[`Elastic::decode`](super::elastic::Elastic::decode)を参照。
    pub fn decode(code: i32) -> Option<Self> {
        let number = code.checked_abs()? - 10211202;
        if !(0..=11213202 - 10211202).contains(&number) {
            return None;
        }
        let x = number / 1001;
        let y = number - x * 1001;
        let cor = (1. - f64::from(y) * 0.001).sqrt();
        Some(Self {
            cor,
            period: 2. * 0.001 * f64::from(x) / (cor + 1.),
            reversed: code < 0,
        })
    }

    pub fn params(&self) -> Vec<f64> {
        vec![self.cor, self.period]
    }

    pub fn set_params(&mut self, params: &[f64]) -> bool {
        let &[cor, period] = params else {
            return false;
        };
        if !Self::is_valid(cor, period) {
            return false;
        }
        self.cor = cor;
        self.period = period;
        true
    }

    pub fn is_valid(cor: f64, period: f64) -> bool {
        real_in_range(cor, 0., 1.) && real_in_range(period, 0., 2.)
    }
}
