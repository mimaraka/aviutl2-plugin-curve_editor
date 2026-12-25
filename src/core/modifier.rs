//! カーブの出力を加工するモディファイア。

use std::f64::consts::PI;

use fastnoise_lite::{FastNoiseLite, FractalType, NoiseType};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::geom::Point;
use super::json::{get_f64, get_i32, get_str, get_u32};
use super::strings::{StringId, Strings};

/// 1次元のPerlinノイズ。スクリプトの`noise()`とノイズモディファイアが共用する。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NoiseSettings {
    pub seed: i32,
    pub frequency: f32,
    pub octaves: i32,
}

impl NoiseSettings {
    pub fn sample(&self, x: f64) -> f64 {
        let mut noise = FastNoiseLite::new();
        noise.set_noise_type(Some(NoiseType::Perlin));
        noise.set_fractal_type(Some(FractalType::FBm));
        noise.set_seed(Some(self.seed));
        noise.set_frequency(Some(self.frequency));
        noise.set_fractal_octaves(Some(self.octaves));
        f64::from(noise.get_noise_2d(x, 0.))
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum ModifierKind {
    Discretization {
        sampling_resolution: u32,
        quantization_resolution: u32,
    },
    Noise {
        seed: i32,
        amplitude: f64,
        frequency: f64,
        phase: f64,
        octaves: i32,
        decay_sharpness: f64,
    },
    SineWave {
        amplitude: f64,
        frequency: f64,
        phase: f64,
    },
    SquareWave {
        amplitude: f64,
        frequency: f64,
        phase: f64,
    },
}

impl ModifierKind {
    /// 「追加」メニューの並び順と一致する既定値の一覧。
    pub fn defaults() -> [ModifierKind; 4] {
        [
            ModifierKind::Discretization {
                sampling_resolution: 10,
                quantization_resolution: 10,
            },
            ModifierKind::Noise {
                seed: 0,
                amplitude: 0.2,
                frequency: 20.,
                phase: 0.,
                octaves: 1,
                decay_sharpness: 50.,
            },
            ModifierKind::SineWave {
                amplitude: 0.2,
                frequency: 10.,
                phase: 0.,
            },
            ModifierKind::SquareWave {
                amplitude: 0.2,
                frequency: 10.,
                phase: 0.,
            },
        ]
    }

    pub fn type_name(&self) -> &'static str {
        match self {
            ModifierKind::Discretization { .. } => "discretization",
            ModifierKind::Noise { .. } => "noise",
            ModifierKind::SineWave { .. } => "sine_wave",
            ModifierKind::SquareWave { .. } => "square_wave",
        }
    }

    pub fn label(&self) -> StringId {
        match self {
            ModifierKind::Discretization { .. } => StringId::ModifierTypeDiscretization,
            ModifierKind::Noise { .. } => StringId::ModifierTypeNoise,
            ModifierKind::SineWave { .. } => StringId::ModifierTypeSineWave,
            ModifierKind::SquareWave { .. } => StringId::ModifierTypeSquareWave,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Modifier {
    pub name: String,
    pub enabled: bool,
    pub kind: ModifierKind,
}

impl Modifier {
    pub fn new(kind: ModifierKind, strings: &Strings) -> Self {
        Self {
            name: strings.get(kind.label()).to_owned(),
            enabled: true,
            kind,
        }
    }

    /// `inner`(1つ手前までのカーブ)にモディファイアを適用した値を返す。
    pub fn apply(
        &self,
        anchor_start: Point,
        anchor_end: Point,
        progress: f64,
        start: f64,
        end: f64,
        inner: &dyn Fn(f64, f64, f64) -> f64,
    ) -> f64 {
        let width = anchor_end.x - anchor_start.x;
        match self.kind {
            ModifierKind::Discretization {
                sampling_resolution,
                quantization_resolution,
            } => {
                // 標本化
                let mut prog = progress;
                if 0 < sampling_resolution && width != 0. {
                    let interval = width / f64::from(sampling_resolution);
                    prog = (prog / interval).floor() * interval;
                }
                let ret = inner(prog, start, end);
                // 量子化
                let height = anchor_end.y - anchor_start.y;
                if 0 < quantization_resolution && start != end && height != 0. {
                    let resolution = f64::from(quantization_resolution);
                    let absolute = (ret - start) / (end - start);
                    let relative = (absolute - anchor_start.y) / height;
                    let quantized = (relative * resolution).floor() / resolution;
                    return start + (anchor_start.y + quantized * height) * (end - start);
                }
                ret
            }
            ModifierKind::Noise {
                seed,
                amplitude,
                frequency,
                phase,
                octaves,
                decay_sharpness,
            } => {
                if width == 0. {
                    return inner(progress, start, end);
                }
                let prog_rel = (progress - anchor_start.x) / width;
                let noise = amplitude
                    * NoiseSettings {
                        seed,
                        frequency: frequency as f32,
                        octaves,
                    }
                    .sample(prog_rel - phase);
                // 両端ではノイズを減衰させる
                let coef = (1. - (-decay_sharpness * prog_rel).exp())
                    * (1. - (-decay_sharpness * (1. - prog_rel)).exp());
                inner(progress, start, end) + noise * coef * (end - start)
            }
            ModifierKind::SineWave {
                amplitude,
                frequency,
                phase,
            } => {
                // 幅0のセグメントではNaNが伝播するため、適用しない
                if width == 0. {
                    return inner(progress, start, end);
                }
                let prog_rel = (progress - anchor_start.x) / width;
                let sine = amplitude * (2. * PI * frequency * (prog_rel - phase)).sin();
                inner(progress, start, end) + sine * (end - start)
            }
            ModifierKind::SquareWave {
                amplitude,
                frequency,
                phase,
            } => {
                if width == 0. {
                    return inner(progress, start, end);
                }
                let prog_rel = (progress - anchor_start.x) / width;
                let square = amplitude.copysign((2. * PI * frequency * (prog_rel - phase)).sin());
                inner(progress, start, end) + square * (end - start)
            }
        }
    }

    pub fn to_json(&self) -> Value {
        let mut data = json!({
            "name": self.name,
            "type": self.kind.type_name(),
            "enabled": self.enabled,
        });
        match self.kind {
            ModifierKind::Discretization {
                sampling_resolution,
                quantization_resolution,
            } => {
                data["sampling_resolution"] = sampling_resolution.into();
                data["quantization_resolution"] = quantization_resolution.into();
            }
            ModifierKind::Noise {
                seed,
                amplitude,
                frequency,
                phase,
                octaves,
                decay_sharpness,
            } => {
                data["seed"] = seed.into();
                data["amplitude"] = amplitude.into();
                data["frequency"] = frequency.into();
                data["phase"] = phase.into();
                data["octaves"] = octaves.into();
                data["decay_sharpness"] = decay_sharpness.into();
            }
            ModifierKind::SineWave {
                amplitude,
                frequency,
                phase,
            }
            | ModifierKind::SquareWave {
                amplitude,
                frequency,
                phase,
            } => {
                data["amplitude"] = amplitude.into();
                data["frequency"] = frequency.into();
                data["phase"] = phase.into();
            }
        }
        data
    }

    /// 名前と有効・無効も復元する。どちらも、ない場合は既定値にする。
    pub fn from_json(data: &Value, strings: &Strings) -> Option<Self> {
        let kind = match get_str(data, "type")? {
            "discretization" => ModifierKind::Discretization {
                sampling_resolution: get_u32(data, "sampling_resolution")?,
                quantization_resolution: get_u32(data, "quantization_resolution")?,
            },
            "noise" => ModifierKind::Noise {
                seed: get_i32(data, "seed")?,
                amplitude: get_f64(data, "amplitude")?,
                frequency: get_f64(data, "frequency")?,
                phase: get_f64(data, "phase")?,
                octaves: get_i32(data, "octaves")?,
                decay_sharpness: get_f64(data, "decay_sharpness")?,
            },
            "sine_wave" => ModifierKind::SineWave {
                amplitude: get_f64(data, "amplitude")?,
                frequency: get_f64(data, "frequency")?,
                phase: get_f64(data, "phase")?,
            },
            "square_wave" => ModifierKind::SquareWave {
                amplitude: get_f64(data, "amplitude")?,
                frequency: get_f64(data, "frequency")?,
                phase: get_f64(data, "phase")?,
            },
            _ => return None,
        };
        let mut modifier = Self::new(kind, strings);
        if let Some(name) = get_str(data, "name") {
            modifier.name = name.to_owned();
        }
        if let Some(enabled) = data.get("enabled").and_then(Value::as_bool) {
            modifier.enabled = enabled;
        }
        Some(modifier)
    }
}
