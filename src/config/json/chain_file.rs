//! File-local definitions only. No editor credentials, persisted settings or device manager.
use super::*;

mod limits;

pub const MAX_BYTES: usize = 512 * 1024;
const FORMAT: &str = "chainhub.action-chains";

#[derive(Debug)]
pub struct Error {
    pub code: &'static str,
    pub path: String,
}

impl Error {
    fn new(code: &'static str, path: impl Into<String>) -> Self {
        Self {
            code,
            path: path.into(),
        }
    }
}

impl From<ConfigError> for Error {
    fn from(e: ConfigError) -> Self {
        let code = match e.detail.as_ref().and_then(|d| d["code"].as_str()) {
            // Object::finish includes the untrusted field name in its path.
            Some("validation.unknown_field") => return Self::new("unknown_field", "$"),
            Some("validation.required") => "required",
            Some("chain_file.missing_call") => "missing_call",
            Some("chain_file.missing_output") => "missing_output",
            Some("validation.cycle") => "cycle",
            Some("validation.depth") => "call_depth",
            Some("validation.loop_depth") => "loop_depth",
            Some("validation.action") => "unknown_action",
            Some("validation.empty_loop") => "empty_loop",
            Some("validation.name") => "invalid_name",
            _ => "invalid_value",
        };
        Self::new(code, e.path)
    }
}

#[derive(Serialize)]
struct Slot {
    id: Uuid,
    name: String,
}

struct Bundle {
    root: ChainId,
    chains: Vec<Chain>,
    slots: Vec<Slot>,
}

#[derive(Serialize)]
struct Native<'a> {
    format: &'static str,
    format_version: u8,
    product_version: String,
    root_chain_id: ChainId,
    chains: &'a [Chain],
    midi_outputs: &'a [Slot],
}

pub fn inspect(bytes: &[u8]) -> Result<Vec<u8>, Error> {
    inspect_for(bytes, true)
}
pub fn inspect_for(bytes: &[u8], output: bool) -> Result<Vec<u8>, Error> {
    if bytes.len() > MAX_BYTES {
        return Err(Error::new("size", "$"));
    }
    let text = std::str::from_utf8(bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes))
        .map_err(|_| Error::new("utf8", "$"))?;
    let native_issue = limits::check(text)?;
    let mut object = Node {
        text,
        path: "$".into(),
    }
    .object()?;
    if object.read::<String>("format")? != FORMAT {
        return Err(Error::new("format", "format"));
    }
    let format_version = match object.take("format_version")?.text {
        "1" => 1,
        "2" if output => 2,
        _ => return Err(Error::new("format_version", "format_version")),
    };
    let (version, bundle) = native(object, native_issue)?;
    let root = bundle.root;
    let (validated, slots) = bundle.validate()?;
    if validated.config().has_keyboard_actions() != (format_version == 2) {
        return Err(Error::new("format_version", "format_version"));
    }
    let result = serde_json::to_vec(&Native {
        format: FORMAT,
        format_version,
        product_version: version,
        root_chain_id: root,
        chains: &validated.config().chains,
        midi_outputs: &slots,
    })
    .map_err(|_| Error::new("serialize", "$"))?;
    if result.len() > MAX_BYTES {
        return Err(Error::new("normalized_size", "$"));
    }
    Ok(result)
}

fn native(mut o: Object<'_>, issue: Option<Error>) -> Result<(String, Bundle), Error> {
    if let Some(e) = issue {
        return Err(e);
    }
    let version: String = o.read("product_version")?;
    let mut parts = version.split('.');
    if parts.clone().count() != 3
        || !parts.all(|p| {
            (1..=10).contains(&p.len())
                && p.bytes().all(|b| b.is_ascii_digit())
                && (p == "0" || !p.starts_with('0'))
        })
    {
        return Err(Error::new("product_version", "product_version"));
    }
    let bundle = Bundle {
        root: ChainId(uuid(o.take("root_chain_id")?)?),
        chains: o.take("chains")?.array(chain)?,
        slots: o.take("midi_outputs")?.array(|n| {
            let mut slot = n.object()?;
            let id = uuid(slot.take("id")?)?;
            let name = slot.read("name")?;
            slot.finish(Slot { id, name })
        })?,
    };
    Ok(o.finish((version, bundle))?)
}

impl Bundle {
    fn validate(self) -> Result<(ValidatedConfig, Vec<Slot>), Error> {
        let mut ids = HashMap::new();
        for (i, c) in self.chains.iter().enumerate() {
            if ids.insert(c.id, i).is_some() {
                return Err(Error::new("duplicate_id", format!("chains[{i}].id")));
            }
        }
        let Some(&start) = ids.get(&self.root) else {
            return Err(Error::new("missing_root", "root_chain_id"));
        };
        let mut unused = HashSet::new();
        for (i, s) in self.slots.iter().enumerate() {
            if ids.contains_key(&ChainId(s.id)) || !unused.insert(s.id) {
                return Err(Error::new("duplicate_id", format!("midi_outputs[{i}].id")));
            }
            check_name(&s.name, format!("midi_outputs[{i}].name"))?;
        }
        let mut visited = vec![false; self.chains.len()];
        let mut pending = vec![start];
        let mut default_needed = false;
        while let Some(i) = pending.pop() {
            if std::mem::replace(&mut visited[i], true) {
                continue;
            }
            walk_actions(
                &self.chains[i].actions,
                &format!("chains[{i}]"),
                0,
                &mut |a, p, _| {
                    match a {
                        Action::CallChain { chain_id } => {
                            let child = ids.get(chain_id).ok_or_else(|| {
                                ConfigError::new(format!("{p}.chain_id"), "missing call")
                                    .coded("chain_file.missing_call")
                            })?;
                            pending.push(*child);
                        }
                        Action::Midi(send) => match send.output {
                            midi::Output::Device { output_id } => {
                                if !self.slots.iter().any(|s| s.id == output_id) {
                                    return Err(ConfigError::new(
                                        format!("{p}.output.output_id"),
                                        "missing output",
                                    )
                                    .coded("chain_file.missing_output"));
                                }
                                unused.remove(&output_id);
                            }
                            midi::Output::Default {} => default_needed = true,
                        },
                        _ => {}
                    }
                    Ok(())
                },
            )?;
        }
        if let Some(i) = visited.iter().position(|v| !v) {
            return Err(Error::new("unreachable", format!("chains[{i}]")));
        }
        if let Some(i) = self.slots.iter().position(|s| unused.contains(&s.id)) {
            return Err(Error::new("unused_output", format!("midi_outputs[{i}]")));
        }
        // These stand-ins exist only for RawConfig's output-existence check.
        // Reuse the first one for default, even if all 16 slots are occupied.
        let mut raw = RawConfig {
            chains: self.chains,
            ..RawConfig::default()
        };
        let placeholder = |id| midi::Device {
            id,
            name: "inspection".into(),
            binding: midi::Binding::Manual {},
            route: None,
        };
        raw.midi.outputs = self.slots.iter().map(|s| placeholder(s.id)).collect();
        if default_needed {
            if raw.midi.outputs.is_empty() {
                raw.midi.outputs.push(placeholder(Uuid::from_u128(1)));
            }
            raw.midi.default_output_id = Some(raw.midi.outputs[0].id);
        }
        Ok((raw.validate()?, self.slots))
    }
}
