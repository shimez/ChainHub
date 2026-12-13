use serde::Serialize;
use std::{fmt, num::NonZeroUsize};

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct FiniteF32(f32);

impl FiniteF32 {
    pub fn new(value: f32) -> Option<Self> {
        value.is_finite().then_some(Self(value))
    }

    pub fn get(self) -> f32 {
        self.0
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "type", content = "value", rename_all = "lowercase")]
pub enum Value {
    Int32(i32),
    Float32(FiniteF32),
    String(String),
    Bool(bool),
}

impl Value {
    pub fn loop_count(&self) -> Result<i32, ResolveError> {
        match self {
            Self::Int32(n @ 1..=10_000) => Ok(*n),
            Self::Int32(_) => Err(ResolveError::LoopRange),
            _ => Err(ResolveError::LoopType),
        }
    }

    pub fn wait_ms(&self) -> Result<u32, ResolveError> {
        match self {
            Value::Int32(ms @ 1..=3_600_000) => Ok(*ms as u32),
            Value::Int32(_) => Err(ResolveError::WaitRange),
            _ => Err(ResolveError::WaitType),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "source", rename_all = "snake_case")]
pub enum ValueSource {
    Fixed { value: Value },
    InputArgument { index: NonZeroUsize },
    LoopIndex,
}

impl ValueSource {
    pub fn resolve<'a>(&'a self, input: &'a [Value]) -> Result<&'a Value, ResolveError> {
        self.resolve_in(input, None)
    }
    pub fn resolve_in<'a>(
        &'a self,
        input: &'a [Value],
        index: Option<&'a Value>,
    ) -> Result<&'a Value, ResolveError> {
        match self {
            Self::LoopIndex => index.ok_or(ResolveError::LoopScope),
            Self::Fixed { value } => Ok(value),
            Self::InputArgument { index } => {
                input
                    .get(index.get() - 1)
                    .ok_or(ResolveError::MissingArgument {
                        index: index.get(),
                        count: input.len(),
                    })
            }
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum ResolveError {
    MissingArgument { index: usize, count: usize },
    WaitType,
    WaitRange,
    LoopType,
    LoopRange,
    LoopScope,
}

impl fmt::Display for ResolveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingArgument { index, count } => {
                write!(f, "argument {index} does not exist ({count} arguments)")
            }
            Self::WaitType => f.write_str("Wait requires int32"),
            Self::WaitRange => f.write_str("Wait requires 1..=3600000 ms"),
            Self::LoopType => f.write_str("Loop count requires int32"),
            Self::LoopRange => f.write_str("Loop count requires 1..=10000"),
            Self::LoopScope => f.write_str("Loop Index requires an enclosing Loop in this Chain"),
        }
    }
}
impl std::error::Error for ResolveError {}
