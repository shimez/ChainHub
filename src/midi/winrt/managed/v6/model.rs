use super::*;
use chainhub::config::midi::Binding as Legacy;

#[derive(Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum Identity {
    UsbGroup(UsbGroup),
    Usb {
        instance: String,
        parent: String,
        container: Uuid,
        ump: Option<String>,
    },
    Ble {
        aep_id: String,
        address: u64,
        address_type: String,
        container: Uuid,
    },
    Loopback {
        transport: Uuid,
        association: Uuid,
        side: String,
    },
    Other {
        instance: String,
        function: String,
    },
}
#[derive(Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum Stored {
    Reselect {},
    WinrtManual {},
    Winrt {
        endpoint_id: String,
        identity: Identity,
    },
}
#[derive(Clone, PartialEq, Eq)]
pub(super) enum Binding {
    Reselect,
    Manual,
    Auto(Key),
}
fn valid(s: &str) -> bool {
    !s.trim().is_empty() && !s.contains('\0')
}
impl Binding {
    fn decode(b: Stored, direction: Direction) -> Check<Self> {
        let (id, identity) = match b {
            Stored::Reselect {} => return Ok(Self::Reselect),
            Stored::WinrtManual {} => return Ok(Self::Manual),
            Stored::Winrt {
                endpoint_id,
                identity,
            } if valid(&endpoint_id) => (endpoint_id, identity),
            _ => return Err(Error::Invalid),
        };
        let proof = match identity {
            Identity::UsbGroup(g) if g.valid() => Proof::UsbGroup(g),
            Identity::Usb {
                instance,
                parent,
                container,
                ump,
            } if valid(&instance)
                && valid(&parent)
                && parent.to_ascii_uppercase().starts_with("USB\\")
                && !container.is_nil()
                && ump.as_deref().is_none_or(valid) =>
            {
                Proof::Usb {
                    instance,
                    parent,
                    container,
                    ump,
                }
            }
            Identity::Ble {
                aep_id,
                address,
                address_type,
                container,
            } if valid(&aep_id)
                && address_type == "public"
                && (1..1 << 48).contains(&address)
                && !container.is_nil() =>
            {
                Proof::Ble {
                    aep: aep_id,
                    address,
                    container,
                }
            }
            Identity::Loopback {
                transport,
                association,
                side,
            } if transport == LOOP
                && !association.is_nil()
                && matches!(side.as_str(), "A" | "B") =>
            {
                Proof::Loop {
                    pair: association,
                    a: side == "A",
                }
            }
            Identity::Other { instance, function }
                if valid(&instance)
                    && instance.to_ascii_uppercase().starts_with("PCI\\")
                    && valid(&function) =>
            {
                Proof::Other { instance, function }
            }
            _ => return Err(Error::Invalid),
        };
        Ok(Self::Auto(Key {
            direction,
            id,
            proof,
        }))
    }
    fn encode(&self) -> Stored {
        let k = match self {
            Self::Reselect => return Stored::Reselect {},
            Self::Manual => return Stored::WinrtManual {},
            Self::Auto(k) => k,
        };
        let identity = match k.proof.clone() {
            Proof::Manual => unreachable!(),
            Proof::UsbGroup(g) => Identity::UsbGroup(g),
            Proof::Usb {
                instance,
                parent,
                container,
                ump,
            } => Identity::Usb {
                instance,
                parent,
                container,
                ump,
            },
            Proof::Ble {
                aep,
                address,
                container,
            } => Identity::Ble {
                aep_id: aep,
                address,
                address_type: "public".into(),
                container,
            },
            Proof::Loop { pair, a } => Identity::Loopback {
                transport: LOOP,
                association: pair,
                side: if a { "A" } else { "B" }.into(),
            },
            Proof::Other { instance, function } => Identity::Other { instance, function },
        };
        Stored::Winrt {
            endpoint_id: k.id.clone(),
            identity,
        }
    }
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Reselect => "reselect",
            Self::Manual => "manual",
            Self::Auto(_) => "auto",
        }
    }
}
#[derive(Deserialize)]
struct Root<'a> {
    #[serde(borrow)]
    midi: Option<Arrays<'a>>,
}
#[derive(Deserialize)]
struct Arrays<'a> {
    #[serde(rename = "enabled")]
    _enabled: bool,
    #[serde(borrow, rename = "default_output_id")]
    _default: &'a RawValue,
    #[serde(borrow)]
    inputs: Vec<Item<'a>>,
    #[serde(borrow)]
    outputs: Vec<Item<'a>>,
}
#[derive(Deserialize)]
struct Item<'a> {
    id: Uuid,
    #[serde(borrow)]
    binding: &'a RawValue,
}

#[derive(Clone, PartialEq)]
pub(super) struct Model {
    pub raw: RawConfig,
    pub bindings: HashMap<Uuid, Binding>,
    pub legacy: bool,
}
pub(super) fn direction(input: bool) -> Direction {
    if input { Input } else { Output }
}
impl Model {
    pub fn has_usb_group(&self) -> bool {
        self.bindings.values().any(|b| {
            matches!(
                b,
                Binding::Auto(Key {
                    proof: Proof::UsbGroup(_),
                    ..
                })
            )
        })
    }
    // Only replace binding spans. All other fields, including duplicate keys
    // and original numeric tokens, go through the existing strict parser.
    pub fn parse(
        text: &str,
        editor: bool,
        resolve: impl FnMut(Uuid, Direction, &str) -> Check<Binding>,
    ) -> Check<Self> {
        Self::parse_edit(text, editor, None, resolve)
    }
    pub fn parse_edit(
        text: &str,
        editor: bool,
        edits: Option<(&mut http::Edits, &RawConfig)>,
        mut resolve: impl FnMut(Uuid, Direction, &str) -> Check<Binding>,
    ) -> Check<Self> {
        let root: Root = serde_json::from_str(text)?;
        let mut replacements = vec![];
        let mut bindings = HashMap::new();
        let mut legacy = false;
        if let Some(arrays) = root.midi {
            for (dir, items) in [(Input, arrays.inputs), (Output, arrays.outputs)] {
                if items.len() > 16 {
                    return Err(Error::Invalid);
                }
                for item in items {
                    let token = item.binding.get();
                    let binding = if editor {
                        resolve(item.id, dir, token)?
                    } else if serde_json::from_str::<Legacy>(token).is_ok() {
                        legacy = true;
                        bindings.insert(item.id, Binding::Reselect);
                        continue;
                    } else {
                        Binding::decode(serde_json::from_str(token)?, dir)?
                    };
                    let start = token.as_ptr() as usize - text.as_ptr() as usize;
                    replacements.push(start..start + token.len());
                    bindings.insert(item.id, binding);
                }
            }
        } else if editor {
            return Err(Error::Request);
        }
        let mut input = text.to_owned();
        replacements.sort_by_key(|r| r.start);
        for range in replacements.into_iter().rev() {
            input.replace_range(range, r#"{"kind":"manual"}"#)
        }
        let mut raw = if edits.is_some() {
            RawConfig::from_http_editor(&input)
        } else if editor {
            RawConfig::from_editor(&input)
        } else {
            RawConfig::from_json(&input)
        }
        .map_err(Error::Config)?;
        if raw.http.enabled {
            for input in &raw.midi.inputs {
                // Manual selections can be replaced without a settings generation.
                // Only a durable identity can support a persisted HTTP permission.
                if let Some(binding @ Binding::Auto(_)) = bindings.get(&input.id) {
                    raw.http
                        .bind_input(input.id, &serde_json::to_vec(&binding.encode())?)
                        .map_err(Error::Config)?;
                }
            }
        }
        if let Some((edits, old)) = edits {
            edits.resolve(&mut raw, old)?;
        }
        raw.clone().validate().map_err(Error::Config)?;
        if editor {
            raw.normalize_layout();
        }
        // The legacy slots are a validation projection only. Execution is
        // derived exclusively from the typed bindings below.
        for d in raw.midi.inputs.iter_mut().chain(&mut raw.midi.outputs) {
            d.binding = Legacy::Manual {}
        }
        let model = Self {
            raw,
            bindings,
            legacy,
        };
        model.registrations(&HashMap::new())?;
        Ok(model)
    }
    pub fn disk(bytes: &[u8]) -> Check<Self> {
        Self::parse(
            std::str::from_utf8(bytes).map_err(|_| Error::Invalid)?,
            false,
            |_, _, _| unreachable!(),
        )
    }
    pub fn registrations(&self, manual: &HashMap<Uuid, Registration>) -> Check<Vec<Registration>> {
        let mut regs: Vec<Registration> = vec![];
        let mut pairs = HashMap::new();
        for (input, d) in self.raw.midi.devices() {
            let reg = match &self.bindings[&d.id] {
                Binding::Reselect => continue,
                Binding::Manual => match manual.get(&d.id) {
                    Some(r) => r.clone(),
                    None => continue,
                },
                Binding::Auto(key) => Registration {
                    id: d.id,
                    key: key.clone(),
                    selection: None,
                },
            };
            if reg.key.direction != direction(input)
                || regs.iter().any(|r| r.key.overlaps(&reg.key))
            {
                return Err(Error::Invalid);
            }
            if let Proof::Loop { pair, a } = reg.key.proof {
                pairs.insert(
                    d.id,
                    crate::midi::thru::Endpoint {
                        pair: pair.to_string(),
                        side_a: a,
                    },
                );
            }
            regs.push(reg);
        }
        crate::midi::thru::check_pairs(&self.raw.midi, &pairs).map_err(Error::Config)?;
        Ok(regs)
    }
    pub fn document(&self, public: Option<(&str, Uuid)>) -> Value {
        let mut doc = if public.is_some() {
            crate::webui::editor_fields(&self.raw)
        } else {
            json!(self.raw)
        };
        for name in ["inputs", "outputs"] {
            for item in doc["midi"][name].as_array_mut().unwrap() {
                let id = Uuid::parse_str(item["id"].as_str().unwrap()).unwrap();
                let b = &self.bindings[&id];
                item["binding"] = match public {
                    Some((rev, salt)) => {
                        json!({"kind":b.kind(),"keep":keep(salt,rev,id,if name=="inputs"{Input}else{Output})})
                    }
                    None => json!(b.encode()),
                }
            }
        }
        doc
    }
}
pub(super) fn keep(salt: Uuid, rev: &str, id: Uuid, dir: Direction) -> String {
    startup::revision(format!("{salt}/{rev}/{id}/{dir:?}").as_bytes()).expect("fixed length digest")
}
