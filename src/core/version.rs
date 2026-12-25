//! プラグインのバージョン。

use std::cmp::Ordering;
use std::fmt;

/// `v2.0-beta1.5`のような形式のバージョン。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Version {
    numbers: Vec<u32>,
    /// 正式版でなければ、その段階(alpha < beta < rc)と番号。
    preview: Option<(Stage, Vec<u32>)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Stage {
    Alpha,
    Beta,
    Rc,
}

impl Stage {
    const ALL: [(&'static str, Stage); 3] = [
        ("alpha", Stage::Alpha),
        ("beta", Stage::Beta),
        ("rc", Stage::Rc),
    ];
}

impl Version {
    /// このプラグインのバージョン。
    pub fn current() -> Self {
        Self::parse(env!("CARGO_PKG_VERSION")).expect("the package version is valid")
    }

    pub fn parse(text: &str) -> Option<Self> {
        let text = text.trim().to_ascii_lowercase();
        let text = text.strip_prefix('v').unwrap_or(&text);
        let split = text
            .find(|c: char| !c.is_ascii_digit() && c != '.')
            .unwrap_or(text.len());
        let (numbers, rest) = text.split_at(split);
        let rest = rest.trim_start_matches(['-', ' ']);
        let preview = if rest.is_empty() {
            None
        } else {
            let (name, stage) = Stage::ALL
                .into_iter()
                .find(|(name, _)| rest.starts_with(name))?;
            let number = rest[name.len()..].trim_start_matches(['.', '-', ' ']);
            let number = if number.is_empty() {
                Vec::new()
            } else {
                parse_numbers(number)?
            };
            Some((stage, number))
        };
        Some(Self {
            numbers: parse_numbers(numbers)?,
            preview,
        })
    }
}

fn parse_numbers(text: &str) -> Option<Vec<u32>> {
    text.split('.').map(|number| number.parse().ok()).collect()
}

/// `1.0`と`1.0.0`は同じバージョンとして扱う。
fn compare_numbers(a: &[u32], b: &[u32]) -> Ordering {
    (0..a.len().max(b.len()))
        .map(|i| {
            let get = |numbers: &[u32]| numbers.get(i).copied().unwrap_or(0);
            get(a).cmp(&get(b))
        })
        .find(|ordering| ordering.is_ne())
        .unwrap_or(Ordering::Equal)
}

impl Version {
    pub fn is_newer_than(&self, other: &Self) -> bool {
        let preview = match (&self.preview, &other.preview) {
            (None, None) => Ordering::Equal,
            (None, Some(_)) => Ordering::Greater,
            (Some(_), None) => Ordering::Less,
            (Some((stage, number)), Some((other_stage, other_number))) => stage
                .cmp(other_stage)
                .then_with(|| compare_numbers(number, other_number)),
        };
        compare_numbers(&self.numbers, &other.numbers)
            .then(preview)
            .is_gt()
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let join = |numbers: &[u32]| {
            numbers
                .iter()
                .map(u32::to_string)
                .collect::<Vec<_>>()
                .join(".")
        };
        write!(f, "{}", join(&self.numbers))?;
        if let Some((stage, number)) = &self.preview {
            let name = match stage {
                Stage::Alpha => "Alpha",
                Stage::Beta => "Beta",
                Stage::Rc => "RC",
            };
            write!(f, " {name}{}", join(number))?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn version(text: &str) -> Version {
        Version::parse(text).unwrap()
    }

    #[test]
    fn ordering() {
        let ascending = [
            "v0.1.0",
            "v1.9",
            "v2.0-alpha3",
            "v2.0-beta1.4",
            "v2.0-beta1.5",
            "2.0",
            "2.0.1",
        ];
        for (i, a) in ascending.iter().enumerate() {
            for (j, b) in ascending.iter().enumerate() {
                assert_eq!(version(a).is_newer_than(&version(b)), i > j, "{a} {b}");
            }
        }
        assert!(!version("1.0.0").is_newer_than(&version("1.0")));
    }

    #[test]
    fn format_and_errors() {
        assert_eq!(version("v2.0-beta1.5").to_string(), "2.0 Beta1.5");
        assert_eq!(Version::current().to_string(), env!("CARGO_PKG_VERSION"));
        assert!(Version::parse("latest").is_none());
        assert!(Version::parse("1.0-nightly").is_none());
    }
}
