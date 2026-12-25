use super::*;
use base64::prelude::*;
use std::{borrow::Cow, io::Write};

pub(super) struct Payload {
    pub target: String,
    pub body: Vec<u8>,
    pub headers: Vec<u16>,
}
impl Drop for Payload {
    fn drop(&mut self) {
        for c in &mut self.headers {
            // This buffer contains the final authentication line.
            unsafe { std::ptr::write_volatile(c, 0) }
        }
    }
}
struct Secret(Vec<u8>);
impl Drop for Secret {
    fn drop(&mut self) {
        for b in &mut self.0 {
            unsafe { std::ptr::write_volatile(b, 0) }
        }
    }
}
struct Values<'a> {
    input: &'a [Value],
    index: Option<&'a Value>,
}
impl Values<'_> {
    fn get<'a>(&'a self, p: &'a Parameter) -> Result<Cow<'a, Value>, Failure> {
        let Parameter::Source(s) = p else {
            return Err(Failure::Invalid);
        };
        let v = s
            .resolve_in(self.input, self.index)
            .map_err(|_| Failure::Invalid)?;
        if let Value::String(s) = v.as_ref() {
            if s.len() > 65536 {
                return Err(Failure::Size);
            }
            if s.contains('\0') {
                return Err(Failure::Invalid);
            }
        }
        Ok(v)
    }
    fn text(&self, p: &Parameter) -> Result<String, Failure> {
        Ok(match self.get(p)?.as_ref() {
            Value::String(s) => s.clone(),
            Value::Int32(n) => n.to_string(),
            Value::Bool(b) => b.to_string(),
            Value::Float32(n) => n.get().to_string(),
        })
    }
    fn json(&self, n: &JsonNode, w: &mut impl Write) -> Result<(), Failure> {
        let put = |w: &mut dyn Write, bytes: &[u8]| w.write_all(bytes).map_err(|_| Failure::Size);
        match n {
            JsonNode::Null => put(w, b"null")?,
            JsonNode::Scalar { value } => {
                match self.get(value)?.as_ref() {
                    Value::String(s) => serde_json::to_writer(w, s),
                    Value::Int32(i) => serde_json::to_writer(w, i),
                    Value::Bool(b) => serde_json::to_writer(w, b),
                    Value::Float32(f) => serde_json::to_writer(w, &f.get()),
                }
                .map_err(|_| Failure::Size)?;
            }
            JsonNode::Array { array } => {
                put(w, b"[")?;
                for (i, item) in array.iter().enumerate() {
                    if i > 0 {
                        put(w, b",")?
                    }
                    self.json(item, w)?
                }
                put(w, b"]")?;
            }
            JsonNode::Object { object } => {
                put(w, b"{")?;
                for (i, item) in object.iter().enumerate() {
                    if i > 0 {
                        put(w, b",")?
                    }
                    serde_json::to_writer(&mut *w, &item.name).map_err(|_| Failure::Size)?;
                    put(w, b":")?;
                    self.json(&item.node, w)?
                }
                put(w, b"}")?;
            }
        }
        Ok(())
    }
}
fn component(out: &mut String, s: &str) -> Result<(), Failure> {
    if out.len() + component_len(s) > 4096 {
        return Err(Failure::Size);
    }
    const HEX: &[u8] = b"0123456789ABCDEF";
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
            out.push(b as char)
        } else {
            out.push('%');
            out.push(HEX[(b >> 4) as usize] as char);
            out.push(HEX[(b & 15) as usize] as char)
        }
    }
    Ok(())
}
impl Payload {
    pub(super) fn build(
        r: &Request,
        p: &Profile,
        input: &[Value],
        index: Option<&Value>,
    ) -> Result<Self, Failure> {
        if p.id != r.profile_id || p.port().is_none() {
            return Err(Failure::Permission);
        }
        r.check_profile(p, usize::from(index.is_some()), false)
            .map_err(|_| Failure::Invalid)?;
        let values = Values { input, index };
        let mut target = r.path.clone();
        for (i, q) in r.query.iter().enumerate() {
            target.push(if i == 0 { '?' } else { '&' });
            component(&mut target, &q.name)?;
            target.push('=');
            component(&mut target, &values.text(&q.value)?)?;
        }
        let mut h = String::new();
        for line in &r.headers {
            h.push_str(&line.name);
            h.push_str(": ");
            h.push_str(&line.value);
            h.push_str("\r\n");
        }
        let body = match &r.body {
            None => Vec::new(),
            Some(Body::Text { value }) => {
                h.push_str("Content-Type: text/plain; charset=utf-8\r\n");
                values.text(value)?.into_bytes()
            }
            Some(Body::Json { root }) => {
                h.push_str("Content-Type: application/json\r\n");
                let mut bytes = vec![0; 65536];
                let mut writer = &mut bytes[..];
                values.json(root, &mut writer)?;
                let len = 65536 - writer.len();
                bytes.truncate(len);
                bytes
            }
        };
        if h.len() > 8192 || body.len() > 65536 {
            return Err(Failure::Size);
        }
        let mut result = Self {
            target,
            body,
            headers: Vec::with_capacity(if p.has_secret() { 8193 } else { h.len() + 1 }),
        };
        result.headers.extend(h.encode_utf16());
        if p.auth.kind != AuthKind::None {
            let blob = p.auth.secret_dpapi.as_ref().ok_or(Failure::Permission)?;
            Protected(blob.clone())
                .with_http_secret(p.binding(), p.auth.kind != AuthKind::Basic, |s| {
                    let mut encoded = Secret(Vec::new());
                    let (prefix, value) = match p.auth.kind {
                        AuthKind::Basic => {
                            let u = p.auth.username.as_ref().ok_or(Failure::Invalid)?;
                            let mut clear = Secret(Vec::with_capacity(u.len() + s.len() + 1));
                            clear.0.extend(u.as_bytes());
                            clear.0.push(b':');
                            clear.0.extend(s);
                            encoded.0.resize(clear.0.len().div_ceil(3) * 4, 0);
                            BASE64_STANDARD
                                .encode_slice(&clear.0, &mut encoded.0)
                                .map_err(|_| Failure::Internal)?;
                            ("Authorization: Basic ".into(), &encoded.0[..])
                        }
                        AuthKind::Bearer => ("Authorization: Bearer ".into(), s),
                        AuthKind::ApiKey => (
                            format!("{}: ", p.auth.header.as_ref().ok_or(Failure::Invalid)?),
                            s,
                        ),
                        _ => return Err(Failure::Invalid),
                    };
                    if h.len() + prefix.len() + value.len() + 2 > 8192 {
                        return Err(Failure::Size);
                    }
                    result.headers.extend(prefix.encode_utf16());
                    result.headers.extend(value.iter().copied().map(u16::from));
                    result.headers.extend([13, 10]);
                    Ok(())
                })
                .map_err(|_| Failure::Permission)??;
        }
        result.headers.push(0);
        Ok(result)
    }
}
