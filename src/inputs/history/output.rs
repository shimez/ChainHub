use super::*;
#[derive(Default, Clone, Copy, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Direction {
    #[default]
    In,
    Out,
    Both,
}

// Only typed, allow-listed summaries cross the observation boundary.
#[derive(Clone, Copy)]
pub enum Detail {
    Osc(Option<SocketAddr>, usize),
    Midi {
        port: Option<Uuid>,
        source: Option<Uuid>,
        connection: Option<u64>,
        word: Option<u32>,
    },
    Http(chainhub::config::http::Method, Uuid),
    Obs(&'static str),
    Keyboard(&'static str),
}
#[derive(Clone, Copy, Serialize)]
pub struct Location {
    pub chain: Uuid,
    pub pc: usize,
    pub iteration: Option<i32>,
}
#[derive(Clone, Copy)]
pub struct Output {
    pub detail: Detail,
    pub result: &'static str,
    pub stage: &'static str,
    pub value: Option<u32>,
    pub run: Option<u64>,
    pub generation: u64,
    pub input: Option<u64>,
    pub start: Arrival,
}
impl Arrival {
    pub fn link(self, source: Option<Self>) -> Option<u64> {
        source
            .filter(|s| s.generation == self.generation)
            .map(|s| s.id)
    }
}
impl History {
    pub fn finish(&self, out: Output, bytes: &[u8], path: Option<Arc<[Location]>>) {
        if self.active.load(SeqCst) != out.start.generation {
            return;
        }
        let arrival = Arrival {
            at: Instant::now(),
            wall: SystemTime::now(),
            ..out.start
        };
        self.insert(arrival, Data::Out(out), bytes, path)
    }
}
impl Row {
    // A truncated packet isn't decodable as a datagram. Preserve complete
    // arguments and the valid UTF-8 prefix of an interrupted string.
    fn partial_arguments(&self) -> Option<Vec<chainhub::value::Value>> {
        use chainhub::value::{FiniteF32, Value};
        let (address, tags) = self.header()?;
        let start = (address.len() + 1).next_multiple_of(4) + (tags.len() + 2).next_multiple_of(4);
        let mut rest = self.payload.get(start..)?;
        let mut values = Vec::new();
        for tag in tags {
            match tag {
                b'T' | b'F' => values.push(Value::Bool(*tag == b'T')),
                b'i' | b'f' => {
                    let Some((word, tail)) = rest.split_first_chunk::<4>() else {
                        break;
                    };
                    rest = tail;
                    values.push(if *tag == b'i' {
                        Value::Int32(i32::from_be_bytes(*word))
                    } else {
                        Value::Float32(FiniteF32::new(f32::from_be_bytes(*word))?)
                    })
                }
                b's' => {
                    let raw = rest.split(|v| *v == 0).next()?;
                    let s = std::str::from_utf8(raw)
                        .unwrap_or_else(|e| std::str::from_utf8(&raw[..e.valid_up_to()]).unwrap());
                    values.push(Value::String(s.to_owned()));
                    let Some(tail) = rest.get((raw.len() + 1).next_multiple_of(4)..) else {
                        break;
                    };
                    rest = tail
                }
                _ => break,
            }
        }
        Some(values)
    }
    pub(super) fn osc(&self, peer: SocketAddr, len: usize) -> Value {
        let decoded = (len <= BYTES)
            .then(|| chainhub::osc::decode(&self.payload).ok())
            .flatten();
        let prefix = self.payload.split(|&v| v == 0).next().unwrap();
        let address = std::str::from_utf8(prefix)
            .unwrap_or_else(|e| std::str::from_utf8(&prefix[..e.valid_up_to()]).unwrap());
        let tags = self.header().map(|(_, t)| String::from_utf8_lossy(t));
        let arguments = if len > BYTES {
            self.partial_arguments()
        } else {
            decoded.map(|m| m.arguments)
        };
        json!({"kind":"osc","peer":peer,"address":address,"address_complete":prefix.len()<BYTES,"types":tags,"arguments":arguments,"truncated":len>BYTES,"original_bytes":len})
    }
}
pub(super) fn short_size(word: u32) -> usize {
    match word as u8 {
        0xc0..=0xdf | 0xf1 | 0xf3 => 2,
        0xf6..=0xff => 1,
        _ => 3,
    }
}
impl Output {
    pub(super) fn render(
        self,
        row: &Row,
        cfg: Option<&chainhub::config::ValidatedConfig>,
    ) -> Value {
        let raw = cfg.map(|c| c.config());
        let mut v = match self.detail {
            Detail::Osc(Some(peer), len) if len > 0 => row.osc(peer, len),
            Detail::Osc(peer, _) => json!({"kind":"osc","peer":peer}),
            Detail::Midi {
                port,
                source,
                connection,
                word,
            } => {
                let name = raw
                    .and_then(|c| c.midi.outputs.iter().find(|p| Some(p.id) == port))
                    .map(|p| &p.name);
                let bytes = word.map(|w| {
                    let b = w.to_le_bytes();
                    let n = short_size(w);
                    b[..n].to_vec()
                });
                json!({"kind":if source.is_some(){"through"}else{"midi"},"port":port,"name":name,"connection":connection,"source":source,"bytes":bytes})
            }
            Detail::Http(method, id) => {
                json!({"kind":"http","method":method,"profile":raw.and_then(|c|c.http.profiles.iter().position(|p|p.id==id)).map(|i|i+1)})
            }
            Detail::Obs(op) => json!({"kind":"obs","operation":op,"name":"OBS"}),
            Detail::Keyboard(op) => json!({"kind":"keyboard","operation":op}),
        };
        let path = row.path.as_deref().unwrap_or_default();
        if let (Some(root), Some(last)) = (path.first(), path.last()) {
            let name = |id| {
                raw.and_then(|c| c.chains.iter().find(|v| v.id().uuid() == id))
                    .map(|c| &c.name)
            };
            v["root"] = json!(root.chain);
            v["chain"] = json!(last.chain);
            v["pc"] = json!(last.pc);
            v["root_name"] = json!(name(root.chain));
            v["chain_name"] = json!(name(last.chain));
            v["path"] = json!(path);
        }
        v["dir"] = json!("OUT");
        v["origin"] = json!(if !path.is_empty() {
            "action"
        } else if matches!(
            self.detail,
            Detail::Midi {
                source: Some(_),
                ..
            }
        ) {
            "through"
        } else {
            "system"
        });
        v["input"] = json!(self.input);
        v["run"] = json!(self.run);
        v["op"] = json!(self.start.id);
        v["started_ms"] = json!(wall(self.start.wall));
        v["elapsed_ms"] = json!(
            row.arrival
                .at
                .saturating_duration_since(self.start.at)
                .as_millis()
        );
        v["result"] = json!(self.result);
        v["stage"] = json!(self.stage);
        v["generation"] = json!(self.generation);
        if let Some(n) = self.value {
            v["value"] = json!(n)
        }
        v
    }
}
