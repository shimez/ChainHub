//! Only file-local IDs cross this boundary. Inspection never authorizes a destination.
use super::*;
use crate::config::http::{Body, JsonNode, Parameter, Rebind, Request};

pub(super) fn slot_name(i: usize) -> String {
    char::from(b'A' + i as u8).to_string()
}
fn unsafe_field() -> Error {
    Error::new("unsafe_http", "chains")
}
fn private_name(name: &str) -> bool {
    let k = name.to_ascii_lowercase().replace(['-', '_'], "");
    [
        "authorization",
        "token",
        "password",
        "secret",
        "cookie",
        "apikey",
        "credential",
        "signature",
    ]
    .iter()
    .any(|word| k.contains(word))
}
fn local(s: &str) -> bool {
    let s = s.trim();
    s.to_ascii_lowercase().starts_with("file:")
        || s.starts_with('/')
        || s.contains('\\')
        || s.as_bytes().get(1) == Some(&b':')
}
fn sensitive(s: &str) -> bool {
    let x = s.trim().to_ascii_lowercase();
    x.contains("://") || x.starts_with("basic ") || x.starts_with("bearer ")
}
fn parameters(
    a: &mut Request,
    mut visit: impl FnMut(&str, &mut Parameter) -> Result<(), Error>,
) -> Result<(), Error> {
    fn node(
        n: &mut JsonNode,
        key: &str,
        f: &mut impl FnMut(&str, &mut Parameter) -> Result<(), Error>,
    ) -> Result<(), Error> {
        match n {
            JsonNode::Null => (),
            JsonNode::Scalar { value } => f(key, value)?,
            JsonNode::Array { array } => {
                for child in array {
                    node(child, key, f)?
                }
            }
            JsonNode::Object { object } => {
                for m in object {
                    if private_name(&m.name) || local(&m.name) || sensitive(&m.name) {
                        return Err(unsafe_field());
                    }
                    node(&mut m.node, &m.name, f)?
                }
            }
        }
        Ok(())
    }
    for q in &mut a.query {
        if private_name(&q.name) || local(&q.name) || sensitive(&q.name) {
            return Err(unsafe_field());
        }
        visit(&q.name, &mut q.value)?
    }
    match &mut a.body {
        Some(Body::Text { value }) => visit("body", value),
        Some(Body::Json { root }) => node(root, "root", &mut visit),
        None => Ok(()),
    }
}
pub(super) fn check(a: &Request) -> Result<(), Error> {
    if private_name(&a.path)
        || a.path.to_ascii_lowercase().starts_with("/users/")
        || a.path.as_bytes().get(2) == Some(&b':')
        || a.headers.iter().any(|h| {
            private_name(&h.name)
                || private_name(&h.value)
                || local(&h.value)
                || sensitive(&h.value)
        })
    {
        return Err(unsafe_field());
    }
    parameters(&mut a.clone(), |_, v| {
        if let Parameter::Source(ValueSource::Fixed {
            value: Value::String(s),
        }) = v
            && (local(s) || sensitive(s) || private_name(s))
        {
            return Err(unsafe_field());
        }
        Ok(())
    })
}
fn walk(
    actions: &mut [Action],
    f: &mut impl FnMut(&mut Action) -> Result<(), Error>,
) -> Result<(), Error> {
    for a in actions {
        f(a)?;
        if let Action::Loop { actions, .. } = a {
            walk(actions, f)?
        }
    }
    Ok(())
}
/// The caller explicitly reviews non-secret strings. Never infer consent from a
/// catalog ID. Unconfirmed scalar strings become local re-entry requirements.
pub fn export(
    config: &ValidatedConfig,
    root: ChainId,
    mut share: impl FnMut(&str, &str) -> bool,
) -> Result<Vec<u8>, Error> {
    let raw = config.config();
    let new_id = ChainId(Uuid::new_v4());
    let mut ids = HashMap::from([(root, new_id)]);
    let mut pending = vec![root];
    let mut midi = HashMap::new();
    let mut http = HashMap::new();
    let mut b = Bundle {
        root: new_id,
        chains: vec![],
        slots: vec![],
        profiles: vec![],
    };
    while let Some(old) = pending.pop() {
        let mut c = config
            .chain(old)
            .ok_or_else(|| Error::new("missing_call", "chains"))?
            .clone();
        c.id = ids[&old];
        walk(&mut c.actions, &mut |a| {
            match a {
                Action::CallChain { chain_id } => {
                    *chain_id = *ids.entry(*chain_id).or_insert_with(|| {
                        pending.push(*chain_id);
                        ChainId(Uuid::new_v4())
                    });
                }
                Action::Midi(send) => {
                    if let midi::Output::Device { output_id } = &mut send.output {
                        let name = &raw
                            .midi
                            .outputs
                            .iter()
                            .find(|o| o.id == *output_id)
                            .ok_or_else(unsafe_field)?
                            .name;
                        *output_id = *midi.entry(*output_id).or_insert_with(|| {
                            let id = Uuid::new_v4();
                            b.slots.push(Slot {
                                id,
                                name: name.clone(),
                            });
                            id
                        });
                    }
                }
                Action::HttpRequest(a) => {
                    let p = raw.http.profile(a.profile_id).ok_or_else(unsafe_field)?;
                    a.profile_id = *http.entry(p.id).or_insert_with(|| {
                        let id = Uuid::new_v4();
                        b.profiles.push(HttpSlot {
                            id,
                            name: slot_name(b.profiles.len()),
                            auth_kind: p.auth.kind,
                        });
                        id
                    });
                    if !share("path", &a.path)
                        || a.headers.iter().any(|h| !share(&h.name, &h.value))
                    {
                        return Err(unsafe_field());
                    }
                    parameters(a, |name, v| {
                        if let Parameter::Source(ValueSource::Fixed {
                            value: Value::String(s),
                        }) = v
                        {
                            if local(s) {
                                *v = Parameter::Missing {
                                    rebind: Rebind::LocalFile,
                                }
                            } else if sensitive(s) || private_name(s) {
                                return Err(unsafe_field());
                            } else if !share(name, s) {
                                *v = Parameter::Missing {
                                    rebind: Rebind::Text,
                                }
                            }
                        }
                        Ok(())
                    })?;
                }
                _ => (),
            }
            Ok(())
        })?;
        b.chains.push(c);
    }
    inspect(&b.encode(env!("CARGO_PKG_VERSION").into())?)
}

#[derive(Default)]
pub struct Bindings {
    pub profiles: HashMap<Uuid, Uuid>,
    pub outputs: HashMap<Uuid, Uuid>,
}
/// Always build a separate draft. Existing root triggers and all file-local
/// identities are kept separate. No name based matching or permission migration.
pub fn import(
    config: &ValidatedConfig,
    bytes: &[u8],
    bindings: &Bindings,
    mut reenter: impl FnMut(Rebind) -> Option<String>,
) -> Result<(RawConfig, ChainId), Error> {
    let (_, mut b) = decode(bytes, true, true, true)?;
    let mut raw = config.config().clone();
    if bindings.profiles.len() != b.profiles.len() || bindings.outputs.len() != b.slots.len() {
        return Err(Error::new("assignment", "slots"));
    }
    let ids: HashMap<_, _> = b
        .chains
        .iter()
        .map(|c| (c.id, ChainId(Uuid::new_v4())))
        .collect();
    for c in &mut b.chains {
        c.id = ids[&c.id];
        walk(&mut c.actions, &mut |a| {
            match a {
                Action::CallChain { chain_id } => *chain_id = ids[chain_id],
                Action::Midi(send) => {
                    if let midi::Output::Device { output_id } = &mut send.output {
                        *output_id = *bindings
                            .outputs
                            .get(output_id)
                            .ok_or_else(|| Error::new("assignment", "midi_outputs"))?;
                    }
                }
                Action::HttpRequest(a) => {
                    a.profile_id = *bindings
                        .profiles
                        .get(&a.profile_id)
                        .ok_or_else(|| Error::new("assignment", "http_profiles"))?;
                    raw.http.revoke(a.profile_id);
                    parameters(a, |_, v| {
                        if let Parameter::Missing { rebind } = v {
                            let s = reenter(*rebind)
                                .filter(|s| !s.trim().is_empty())
                                .ok_or_else(|| Error::new("rebind", "chains"))?;
                            if *rebind == Rebind::LocalFile && !local(&s) {
                                return Err(unsafe_field());
                            }
                            *v = Parameter::Source(ValueSource::Fixed {
                                value: Value::String(s),
                            })
                        }
                        Ok(())
                    })?;
                }
                _ => (),
            }
            Ok(())
        })?;
    }
    raw.chains.extend(b.chains);
    raw.clone().validate()?;
    Ok((raw, ids[&b.root]))
}
