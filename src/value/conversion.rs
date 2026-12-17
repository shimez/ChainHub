//! Checked conversion plans. Only the explicit rule is persisted; the destination
//! is derived from the owning action, never from a user-supplied output range.
use super::{FiniteF32, Value};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Kind {
    Int32,
    Float32,
    Bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(untagged)]
pub(crate) enum Number {
    Int(i32),
    Float(FiniteF32),
}
impl Number {
    pub(crate) fn wide(self) -> f64 {
        match self {
            Self::Int(n) => n.into(),
            Self::Float(n) => n.get().into(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Policy {
    Error,
    Clamp,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(tag = "test", rename_all = "snake_case")]
pub(crate) enum Test {
    Nonzero,
    AtLeast { threshold: Number },
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub(crate) enum Rule {
    Cast,
    Linear {
        in_min: Number,
        in_max: Number,
        out_start: Number,
        out_end: Number,
        #[serde(skip_serializing_if = "Option::is_none")]
        out_of_range: Option<Policy>,
    },
    Bool {
        #[serde(flatten)]
        condition: Test,
    },
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Target {
    Osc,
    Wait,
    Loop,
    Midi(i32, i32),
    Absolute,
    Relative,
    State,
}
impl Target {
    pub(crate) fn check(self, value: &Value) -> Result<(), &'static str> {
        match self {
            Self::Osc => Ok(()),
            Self::Wait => value
                .wait_ms()
                .map(drop)
                .map_err(|_| "Wait: Int32 1～3600000 ms"),
            Self::Loop => value
                .loop_count()
                .map(drop)
                .map_err(|_| "Loop: Int32 1～10000"),
            Self::Midi(lo, hi) => match value {
                Value::Int32(n) if (lo..=hi).contains(n) => Ok(()),
                _ => Err("MIDI: Int32 の許容範囲外です"),
            },
            Self::State => match value {
                Value::Bool(_) => Ok(()),
                _ => Err("Bool が必要です"),
            },
            Self::Absolute | Self::Relative => {
                let Value::Float32(n) = value else {
                    return Err("音量は Float32 が必要です");
                };
                let bounds = if self == Self::Absolute {
                    -100.0..=26.0
                } else {
                    -126.0..=126.0
                };
                if bounds.contains(&n.get()) {
                    Ok(())
                } else {
                    Err("音量の許容範囲外です")
                }
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Conversion {
    from: Kind,
    to: Kind,
    #[serde(flatten)]
    rule: Rule,
    #[serde(skip)]
    target: Target,
}

fn output(kind: Kind, n: f64) -> Result<Value, &'static str> {
    match kind {
        Kind::Int32 => {
            let n = n.round();
            if !(i32::MIN as f64..=i32::MAX as f64).contains(&n) {
                return Err("Int32 の範囲外です");
            }
            Ok(Value::Int32(n as i32))
        }
        Kind::Float32 => FiniteF32::new(n as f32)
            .map(Value::Float32)
            .ok_or("Float32 の範囲外です"),
        Kind::Bool => Err("数値の出力型が必要です"),
    }
}

impl Conversion {
    pub(crate) fn new(
        from: Kind,
        to: Kind,
        rule: Rule,
        target: Target,
    ) -> Result<Self, (&'static str, &'static str)> {
        use Kind::*;
        match rule {
            Rule::Cast if from == to || to == Bool => {
                return Err(("to", "Cast の型の組み合わせが不正です"));
            }
            Rule::Linear {
                in_min,
                in_max,
                out_start,
                out_end,
                ..
            } => {
                if in_min.wide() >= in_max.wide() {
                    return Err(("in_max", "入力の最大値は最小値より大きくしてください"));
                }
                for (field, n) in [("out_start", out_start), ("out_end", out_end)] {
                    output(to, n.wide())
                        .and_then(|v| target.check(&v))
                        .map_err(|e| (field, e))?;
                }
            }
            Rule::Bool { .. } if from == Bool || to != Bool => {
                return Err(("to", "Bool 判定は数値から Bool への変換です"));
            }
            _ => {}
        }
        match (target, to) {
            (Target::Osc, _)
            | (Target::Wait | Target::Loop | Target::Midi(..), Int32)
            | (Target::Absolute | Target::Relative, Float32)
            | (Target::State, Bool) => {}
            _ => return Err(("to", "操作に対応していない出力型です")),
        }
        Ok(Self {
            from,
            to,
            rule,
            target,
        })
    }

    pub(crate) fn apply(&self, value: &Value) -> Result<(Value, bool), &'static str> {
        // Every finite f32/i32 is exact in f64. Even the largest difference
        // of two f32 endpoints fits, and interpolation is confined to [0,1].
        let x: f64 = match (self.from, value) {
            (Kind::Int32, Value::Int32(n)) => (*n).into(),
            (Kind::Float32, Value::Float32(n)) => n.get().into(),
            (Kind::Bool, Value::Bool(b)) => u8::from(*b).into(),
            _ => return Err("入力型が一致しません"),
        };
        let mut clamped = false;
        let result = match self.rule {
            Rule::Cast => output(self.to, x)?,
            Rule::Bool { condition } => Value::Bool(match condition {
                Test::Nonzero => x != 0.0,
                Test::AtLeast { threshold } => x >= threshold.wide(),
            }),
            Rule::Linear {
                in_min,
                in_max,
                out_start,
                out_end,
                out_of_range,
            } => {
                let (lo, hi, a, b) = (
                    in_min.wide(),
                    in_max.wide(),
                    out_start.wide(),
                    out_end.wide(),
                );
                clamped = x < lo || x > hi;
                if clamped && out_of_range != Some(Policy::Clamp) {
                    return Err("入力範囲外です（Error）");
                }
                let y = if x <= lo {
                    a
                } else if x >= hi {
                    b
                } else {
                    a + (x - lo) / (hi - lo) * (b - a)
                };
                output(self.to, y)?
            }
        };
        self.target.check(&result)?;
        Ok((result, clamped))
    }
}
