//! One OSC Message per IPv4 UDP datagram. Lengths include the terminating NUL and padding.
use crate::value::{FiniteF32, Value};
use std::fmt;

pub const MAX_DATAGRAM: usize = 65_507;

#[derive(Debug, PartialEq)]
pub struct Message {
    pub address: String,
    pub arguments: Vec<Value>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct WireError(&'static str);
impl fmt::Display for WireError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.0)
    }
}
impl std::error::Error for WireError {}

fn string<'a>(rest: &mut &'a [u8]) -> Result<&'a str, WireError> {
    let end = rest
        .iter()
        .position(|&b| b == 0)
        .ok_or(WireError("missing NUL"))?;
    let padded = (end + 1).next_multiple_of(4);
    let (field, tail) = rest
        .split_at_checked(padded)
        .ok_or(WireError("short OSC string"))?;
    if field[end..].iter().any(|&b| b != 0) {
        return Err(WireError("nonzero padding"));
    }
    *rest = tail;
    std::str::from_utf8(&field[..end]).map_err(|_| WireError("invalid UTF-8"))
}

pub fn decode(mut data: &[u8]) -> Result<Message, WireError> {
    if data.len() > MAX_DATAGRAM || !data.len().is_multiple_of(4) {
        return Err(WireError("invalid datagram length"));
    }
    let address = string(&mut data)?;
    if address == "#bundle" {
        return Err(WireError("OSC Bundle unsupported"));
    }
    if !address.starts_with('/') {
        return Err(WireError("invalid address"));
    }
    let tags = string(&mut data)?
        .strip_prefix(',')
        .ok_or(WireError("missing comma"))?;
    let mut arguments = Vec::new();
    for tag in tags.bytes() {
        let value = match tag {
            b'i' | b'f' => {
                let (word, tail) = data
                    .split_first_chunk::<4>()
                    .ok_or(WireError("short number"))?;
                data = tail;
                if tag == b'i' {
                    Value::Int32(i32::from_be_bytes(*word))
                } else {
                    Value::Float32(
                        FiniteF32::new(f32::from_be_bytes(*word))
                            .ok_or(WireError("nonfinite Float32"))?,
                    )
                }
            }
            b's' => Value::String(string(&mut data)?.to_owned()),
            b'T' => Value::Bool(true),
            b'F' => Value::Bool(false),
            _ => return Err(WireError("unsupported type tag")),
        };
        arguments.push(value);
    }
    if !data.is_empty() {
        return Err(WireError("trailing bytes"));
    }
    Ok(Message {
        address: address.to_owned(),
        arguments,
    })
}

fn padded_string_size(s: &str) -> Result<usize, WireError> {
    if s.len() > MAX_DATAGRAM || s.as_bytes().contains(&0) {
        return Err(WireError("invalid OSC string"));
    }
    Ok((s.len() + 1).next_multiple_of(4))
}
fn append_string(out: &mut Vec<u8>, s: &str) {
    out.extend_from_slice(s.as_bytes());
    out.resize((out.len() + 1).next_multiple_of(4), 0);
}
pub fn encode(message: &Message) -> Result<Vec<u8>, WireError> {
    encode_values(&message.address, message.arguments.iter())
}
pub fn encode_values<'a>(
    address: &str,
    arguments: impl ExactSizeIterator<Item = &'a Value> + Clone,
) -> Result<Vec<u8>, WireError> {
    if !address.starts_with('/') || arguments.len() > MAX_DATAGRAM {
        return Err(WireError("invalid address or argument count"));
    }
    let mut size = padded_string_size(address)? + (arguments.len() + 2).next_multiple_of(4);
    for value in arguments.clone() {
        size += match value {
            Value::String(s) => padded_string_size(s)?,
            Value::Bool(_) => 0,
            _ => 4,
        };
        if size > MAX_DATAGRAM {
            return Err(WireError("message too large"));
        }
    }
    if size > MAX_DATAGRAM {
        return Err(WireError("message too large"));
    }
    let mut out = Vec::with_capacity(size);
    append_string(&mut out, address);
    out.push(b',');
    for value in arguments.clone() {
        out.push(match value {
            Value::String(_) => b's',
            Value::Int32(_) => b'i',
            Value::Float32(_) => b'f',
            Value::Bool(true) => b'T',
            Value::Bool(false) => b'F',
        });
    }
    out.resize((out.len() + 1).next_multiple_of(4), 0);
    for value in arguments {
        match value {
            Value::Int32(i) => out.extend(i.to_be_bytes()),
            Value::Float32(f) => out.extend(f.get().to_be_bytes()),
            Value::String(s) => append_string(&mut out, s),
            Value::Bool(_) => {}
        }
    }
    Ok(out)
}
