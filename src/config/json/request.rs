use super::super::http::*;
use super::*;

// Reject serde's positional struct / externally tagged unit alternatives.
pub(super) fn settings(n: Node<'_>) -> Result<Settings, ConfigError> {
    let mut root = n.object()?;
    root.take("profiles")?.array(|p| {
        let mut obj = p.object()?;
        uuid(obj.take("id")?)?;
        obj.take("auth")?
            .object()?
            .take("kind")?
            .string_enum::<AuthKind>()
    })?;
    root.take("approvals")?
        .array(|a| uuid(a.object()?.take("profile_id")?))?;
    n.read()
}

pub(super) fn policy(o: &mut Object<'_>) -> Result<FailurePolicy, ConfigError> {
    if o.fields.contains_key("stop_on_failure") {
        o.read("stop_on_failure")
    } else {
        Ok(Default::default())
    }
}
fn parameter(n: Node<'_>) -> Result<Parameter, ConfigError> {
    let mut o = n.object()?;
    if o.fields.contains_key("rebind") {
        let rebind = o.take("rebind")?.string_enum()?;
        return o.finish(Parameter::Missing { rebind });
    }
    source(n, Target::Osc).map(Parameter::Source)
}
fn tree(n: Node<'_>, level: usize, left: &mut usize) -> Result<JsonNode, ConfigError> {
    if level > 16 || *left == 0 {
        return Err(ConfigError::new(n.path, "JSON limit"));
    }
    *left -= 1;
    if n.text == "null" {
        return Ok(JsonNode::Null);
    }
    let mut o = n.object()?;
    let v = if o.fields.contains_key("array") {
        JsonNode::Array {
            array: o.take("array")?.array(|n| tree(n, level + 1, left))?,
        }
    } else if o.fields.contains_key("object") {
        JsonNode::Object {
            object: o.take("object")?.array(|n| {
                let mut m = n.object()?;
                let name = m.read("name")?;
                let node = tree(m.take("node")?, level + 1, left)?;
                m.finish(Member { name, node })
            })?,
        }
    } else {
        JsonNode::Scalar {
            value: parameter(o.take("value")?)?,
        }
    };
    o.finish(v)
}
fn body(n: Node<'_>) -> Result<Option<Body>, ConfigError> {
    if n.text == "null" {
        return Ok(None);
    }
    let mut o = n.object()?;
    let b = match o.read::<String>("kind")?.as_str() {
        "text" => Body::Text {
            value: parameter(o.take("value")?)?,
        },
        "json" => Body::Json {
            root: tree(o.take("root")?, 1, &mut 1024)?,
        },
        _ => return Err(ConfigError::new(n.path, "body type")),
    };
    o.finish(Some(b))
}
pub(super) fn parse(o: &mut Object<'_>) -> Result<Request, ConfigError> {
    Ok(Request {
        profile_id: uuid(o.take("profile_id")?)?,
        method: o.take("method")?.string_enum()?,
        path: o.read("path")?,
        query: o.take("query")?.array(|n| {
            let mut q = n.object()?;
            let name = q.read("name")?;
            let value = parameter(q.take("value")?)?;
            q.finish(Query { name, value })
        })?,
        headers: o.take("headers")?.array(|n| {
            let mut h = n.object()?;
            let name = h.read("name")?;
            let value = h.read("value")?;
            h.finish(Header { name, value })
        })?,
        body: body(o.take("body")?)?,
        timeout_ms: o.read("timeout_ms")?,
        stop_on_failure: policy(o)?,
    })
}
