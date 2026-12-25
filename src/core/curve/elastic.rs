//! 振動カーブの計算と、コード(整数値)との相互変換。

use std::f64::consts::PI;

use super::base::GraphBase;
use crate::core::geom::{Point, clamp, real_in_range};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Elastic {
    pub amplitude: f64,
    pub frequency: f64,
    pub decay: f64,
    pub reversed: bool,
}

impl Default for Elastic {
    fn default() -> Self {
        Self {
            amplitude: 1.,
            frequency: 5.,
            decay: 6.,
            reversed: false,
        }
    }
}

impl Elastic {
    pub fn value(&self, base: &GraphBase, progress: f64) -> f64 {
        let mut progress = base.relative_progress(progress);
        if self.reversed {
            progress = 1. - progress;
        }
        let mut ret = self.oscillate(progress);
        if self.reversed {
            ret = 1. - ret;
        }
        base.start.y + base.height() * ret
    }

    /// 始値0、終値1の減衰振動。
    fn oscillate(&self, progress: f64) -> f64 {
        let decay = self.decay;
        let omega = 2. * PI * self.frequency;
        let exp_k = (-decay).exp();
        let wave = |t: f64| {
            let coef = if decay == 0. {
                1. - t
            } else {
                (exp_k.powf(t) - exp_k) / (1. - exp_k)
            };
            1. - coef * (omega * t).cos()
        };
        // 1階・2階の導関数(の定数倍)
        let derivative = |t: f64| {
            let (sin, cos) = (omega * t).sin_cos();
            if decay == 0. {
                cos + omega * (1. - t) * sin
            } else {
                let exp_kt = exp_k.powf(t);
                decay * exp_kt * cos + omega * (exp_kt - exp_k) * sin
            }
        };
        let second_derivative = |t: f64| {
            let (sin, cos) = (omega * t).sin_cos();
            if decay == 0. {
                omega * omega * (1. - t) * cos - 2. * omega * sin
            } else {
                let exp_kt = exp_k.powf(t);
                let omega_sq = omega * omega;
                ((omega_sq - decay * decay) * exp_kt - omega_sq * exp_k) * cos
                    - 2. * omega * decay * exp_kt * sin
            }
        };

        // 最初の極値をとる位置をニュートン法で求める
        let mut extremum_t = (0.5 - (decay / self.frequency).sqrt() * 0.05) / self.frequency;
        for _ in 0..3 {
            extremum_t -= derivative(extremum_t) / second_derivative(extremum_t);
        }
        let extremum = wave(extremum_t);
        let value = wave(progress);
        if progress < extremum_t {
            (self.amplitude * (extremum - 1.) + 1.) / extremum * value
        } else {
            self.amplitude * (value - 1.) + 1.
        }
    }

    pub fn amp_handle_y(&self, base: &GraphBase) -> f64 {
        base.start.y.max(base.end.y) + self.amplitude * base.height().abs()
    }

    pub fn set_amp_handle(&mut self, base: &GraphBase, y: f64) {
        self.amplitude = clamp(
            (y - base.start.y.max(base.end.y)) / base.height().abs(),
            0.,
            1.,
        );
    }

    /// 振動数・減衰のハンドルの基準となる高さ。
    pub fn freq_decay_root_y(&self, base: &GraphBase) -> f64 {
        if self.reversed {
            base.start.y
        } else {
            base.end.y
        }
    }

    pub fn freq_decay_handle(&self, base: &GraphBase) -> Point {
        let half_period = 0.5 / self.frequency;
        let x = if self.reversed {
            1. - half_period
        } else {
            half_period
        };
        Point::new(
            base.start.x + base.width() * x,
            self.freq_decay_root_y(base) - (-(self.decay - 1.) * 0.1).exp() * base.height().abs(),
        )
    }

    pub fn set_freq_decay_handle(&mut self, base: &GraphBase, pos: Point) {
        let height = base.height().abs();
        let half_period = if self.reversed {
            base.end.x - pos.x
        } else {
            pos.x - base.start.x
        };
        let decay = pos.y - self.freq_decay_root_y(base) + height;
        self.frequency = (0.5 / (half_period / base.width()).max(0.0001)).max(0.5);
        self.decay = -10. * (-clamp(decay / height, 0., 0.9999) + 1.).ln() + 1.;
    }

    pub fn encode(&self) -> i32 {
        let f = (500. / self.frequency) as i32;
        let a = (100. * self.amplitude) as i32;
        let k = -((100. * ((-(self.decay - 1.) * 0.1).exp() - 1.)) as i32);
        let code = 1 + a + k * 101 + f * 101 * 101;
        if self.reversed { -code } else { code }
    }

    /// | 範囲(絶対値) | 用途 |
    /// |---|---|
    /// | 1 ~ 10211201 | 振動 |
    /// | 10211202 ~ 11213202 | バウンス |
    ///
    /// 負の値は反転したカーブを表す。
    pub fn decode(code: i32) -> Option<Self> {
        let number = code.checked_abs()? - 1;
        if !(0..10211201).contains(&number) {
            return None;
        }
        let f = number / (101 * 101);
        let k = (number - f * 101 * 101) / 101;
        let a = number - f * 101 * 101 - k * 101;
        Some(Self {
            amplitude: f64::from(a.clamp(0, 100)) * 0.01,
            frequency: 0.5 / (f64::from(f) * 0.001).max(0.001),
            decay: -10. * (f64::from(-k) * 0.01 + 1.).ln() + 1.,
            reversed: code < 0,
        })
    }

    pub fn params(&self) -> Vec<f64> {
        vec![self.amplitude, self.frequency, self.decay]
    }

    pub fn set_params(&mut self, params: &[f64]) -> bool {
        let &[amplitude, frequency, decay] = params else {
            return false;
        };
        if !Self::is_valid(amplitude, frequency, decay) {
            return false;
        }
        self.amplitude = amplitude;
        self.frequency = frequency;
        self.decay = decay;
        true
    }

    pub fn is_valid(amplitude: f64, frequency: f64, decay: f64) -> bool {
        real_in_range(amplitude, 0., 1.) && frequency >= 0.5 && decay >= 1.
    }
}
