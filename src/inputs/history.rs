//! One lazily allocated pool. Producers never wait for a reader or format JSON.
use super::*;
use serde::Serialize;
use std::{
    collections::VecDeque,
    net::SocketAddr,
    time::{SystemTime, UNIX_EPOCH},
};

const BYTES: usize = 1024;
const ROWS: usize = 100;
const CANDIDATES: usize = 16;
mod output;
pub use output::*;
#[cfg(test)]
impl History {
    pub(crate) fn monitor_for_test(&self, direction: Direction, keys: bool) {
        let now = Instant::now();
        self.open(
            &Lease {
                monitor: None,
                _permit: Arc::new(Semaphore::new(1)).try_acquire_owned().unwrap(),
                mode: Mode::Monitor,
                token: Uuid::new_v4(),
                number: 0,
                hard: now + MINUTE * 10,
                until: now + TTL,
                keys,
                boundary: 0,
                next_read: now,
                prune: None,
            },
            1,
            Source::All,
            None,
            direction,
        );
    }
    pub(crate) fn read_test(&self, copy: bool) -> Value {
        self.page(1, 1, 0, copy, None).1
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn late_counters_cannot_cross_clear_or_session() {
        for close in [false, true] {
            let h = pool(Mode::Monitor);
            let old = h.arrival().unwrap();
            if close {
                h.clear();
                h.monitor_for_test(Direction::Both, false);
            } else {
                h.change(Action::Clear);
            }
            for counter in [&h.lost, &h.outside] {
                h.count(old.generation, counter);
            }
            let page = h.page(1, 2, 0, false, None).1;
            assert_eq!(page["lost"], 0);
            assert_eq!(page["excluded"], 0);
            let current = h.arrival().unwrap();
            h.count(current.generation, &h.lost);
            h.count(current.generation, &h.outside);
            h.change(Action::Pause);
            h.count(current.generation, &h.lost);
            let page = h.page(1, 3, 0, false, None).1;
            assert_eq!(page["lost"], 1);
            assert_eq!(page["excluded"], 1);
        }
    }
    #[test]
    fn monitor_out_only_keeps_ids_after_input_eviction_and_expiry() {
        for direction in [Direction::Out, Direction::Both] {
            let h = History::default();
            h.monitor_for_test(direction, false);
            let source = h.arrival().unwrap();
            let peer = "127.0.0.1:2".parse().unwrap();
            h.osc(source, peer, b"/x\0\0,\0\0\0");
            for _ in 0..101 {
                h.osc(h.arrival().unwrap(), peer, b"/x\0\0,\0\0\0")
            }
            let start = h.operation(false).unwrap();
            h.finish(
                Output {
                    start,
                    run: Some(1),
                    generation: 5,
                    input: start.link(Some(source)),
                    detail: Detail::Obs("GetVersion"),
                    result: "response_ok",
                    stage: "responded",
                    value: None,
                },
                &[],
                None,
            );
            let p = h.read_test(false);
            assert_eq!(p["rows"][0]["input"], source.id);
            assert_eq!(
                p["rows"].as_array().unwrap().len(),
                if direction == Direction::Out { 1 } else { 100 }
            );
            h.maintain(Instant::now() + MINUTE, false);
            assert!(h.store.lock().unwrap().as_ref().unwrap().rows.is_empty())
        }
    }
    #[test]
    fn integrated_budget_consent_and_late_completions() {
        let h = pool(Mode::Monitor);
        let peer = "127.0.0.1:1".parse().unwrap();
        let mut packet = b"/x\0\0,is\0\0\0\0\x01".to_vec();
        packet.extend("値".repeat(600).as_bytes());
        packet.resize((packet.len() + 1).next_multiple_of(4), 0);
        let origin = h.arrival().unwrap();
        let make = |start: Arrival, detail| Output {
            start,
            detail,
            input: start.link(Some(origin)),
            run: Some(7),
            generation: 1,
            result: "api_ok",
            stage: "api_returned",
            value: None,
        };
        for _ in 0..52 {
            h.osc(h.arrival().unwrap(), peer, &packet);
            h.finish(
                make(
                    h.operation(false).unwrap(),
                    Detail::Osc(Some(peer), packet.len()),
                ),
                &packet,
                None,
            )
        }
        let p = h.page(1, 1, 1, false, None).1;
        assert_eq!(p["bytes"], 102400);
        assert_eq!(p["overwritten"], 4);
        assert_eq!(p["unavailable"], 3);
        for row in p["rows"].as_array().unwrap() {
            assert_eq!(row["original_bytes"], packet.len());
            assert_eq!(row["truncated"], true);
            assert_eq!(row["arguments"][0]["value"], 1);
            assert_eq!(row["arguments"][1]["value"], "値".repeat((1024 - 12) / 3));
        }
        let key = make(h.operation(true).unwrap(), Detail::Keyboard("down"));
        h.finish(key, &[], None);
        assert_eq!(h.read_test(false)["rows"][0]["kind"], "keyboard");
        let copy: Value =
            serde_json::from_str(h.read_test(true)["text"].as_str().unwrap()).unwrap();
        assert_eq!(copy[0]["kind"], "keyboard");
        assert!(copy[0].get("key").is_none());
        h.maintain(Instant::now(), false);
        assert!(h.operation(true).is_none());
        h.finish(key, &[], None);
        assert_eq!(h.read_test(false)["rows"].as_array().unwrap().len(), 99);
        let old = make(h.operation(false).unwrap(), Detail::Obs("GetVersion"));
        h.change(Action::Clear);
        h.finish(old, &[], None);
        assert_eq!(h.page(1, 2, 0, false, None).1["rows"], json!([]));
        assert_eq!(h.operation(false).unwrap().link(Some(origin)), None);
        assert!(pool(Mode::Learn).operation(false).is_none());
    }
    fn pool(mode: Mode) -> History {
        let h = History::default();
        let now = Instant::now();
        let lease = Lease {
            monitor: None,
            _permit: Arc::new(Semaphore::new(1)).try_acquire_owned().unwrap(),
            mode,
            token: Uuid::new_v4(),
            number: 0,
            hard: now
                + if mode == Mode::Learn {
                    MINUTE
                } else {
                    MINUTE * 10
                },
            until: now + TTL,
            keys: true,
            boundary: 0,
            next_read: now,
            prune: None,
        };
        assert!(h.arrival().is_none());
        h.open(
            &lease,
            1,
            Source::All,
            None,
            if mode == Mode::Learn {
                Direction::In
            } else {
                Direction::Both
            },
        );
        h
    }
    #[test]
    fn slot_budget_expiry_and_inflight_fences() {
        let h = pool(Mode::Monitor);
        let at = h.arrival().unwrap();
        let peer = "127.0.0.1:1".parse().unwrap();
        let packet = [b'x'; 1028];
        for _ in 0..101 {
            h.osc(at, peer, &packet)
        }
        let get = |generation| h.page(1, generation, 0, false, None);
        let (_, page) = get(1);
        assert_eq!(page["bytes"], 102400);
        assert_eq!(page["oldest"], 2);
        assert_eq!(page["overwritten"], 1);
        assert_eq!(page["rows"][0]["eligible"], false);
        let lock = h.store.lock().unwrap();
        h.osc(at, peer, &packet);
        drop(lock);
        assert_eq!(get(1).1["lost"], 1);
        h.change(Action::Pause);
        assert!(h.arrival().is_none());
        h.maintain(at.at + MINUTE - Duration::from_nanos(1), true);
        assert_eq!(get(2).1["bytes"], 102400);
        h.maintain(at.at + MINUTE, true);
        assert_eq!(get(2).1["bytes"], 0);
        h.change(Action::Resume);
        h.change(Action::Clear);
        h.osc(at, peer, &packet);
        assert_eq!(get(3).0, 410);
        assert_eq!(get(4).1["bytes"], 0);
        h.clear();
        assert!(h.store.lock().unwrap().is_none());
        assert_eq!(get(4).0, 410);
    }
    #[test]
    fn osc_learn_groups_exact_conditions_and_rejects_incomplete_messages() {
        let h = pool(Mode::Learn);
        let send = |data: &[u8]| h.osc(h.arrival().unwrap(), "127.0.0.1:9".parse().unwrap(), data);
        for data in [
            b"/a\0\0,T\0\0",
            b"/a\0\0,F\0\0",
            b"/a\0\0,T\0\0",
            b"/a\0\0,\0\0\0",
        ] {
            send(data);
        }
        for bits in [0.0f32, -0.0, 1.0] {
            send(&[b"/a\0\0,f\0\0".as_slice(), &bits.to_be_bytes()].concat());
        }
        send(b"/a\0\0,i\0\0\0\0\0\x01");
        send(b"/a\0\0,i\0\0");
        send(b"/a\0\0,h\0\0");
        let mut long = b"/a\0\0,s\0\0".to_vec();
        long.resize(BYTES + 3, b'x');
        long.push(0);
        send(&long);
        let page = h.page(1, 1, 0, false, None).1;
        assert_eq!(page["excluded"], 3);
        let rows = page["rows"].as_array().unwrap();
        assert_eq!(rows.len(), 6);
        assert_eq!(rows[0]["count"], 2);
        assert_eq!(rows[3]["count"], 2);
        for row in rows {
            let (c, _) = h
                .candidate(1, 1, row["id"].as_u64().unwrap(), Instant::now())
                .unwrap();
            assert_eq!(c["arguments"], row["arguments"]);
        }
    }
    #[test]
    fn midi_generation_normalization_and_candidate_cap() {
        let h = pool(Mode::Learn);
        let at = h.arrival().unwrap();
        let port = Uuid::new_v4();
        let send = |connection, bytes| {
            h.midi(
                at,
                Midi {
                    port,
                    connection,
                    serial: 2,
                    bytes,
                    len: 3,
                },
            )
        };
        send(1, [144, 60, 0]);
        send(1, [128, 60, 32]);
        send(2, [128, 60, 32]);
        for ch in 0..16 {
            send(2, [176 + ch, 7, 45])
        }
        send(1, [144, 60, 0]);
        let (_, v) = h.page(1, 1, 0, false, None);
        assert_eq!(v["rows"].as_array().unwrap().len(), 16);
        assert_eq!(v["rows"][0]["count"], 3);
        assert_eq!(v["rows"][0]["id"], 1);
        assert_eq!(v["overflow"], 2);
        h.change(Action::Retry);
        send(1, [128, 60, 0]);
        assert_eq!(h.page(1, 2, 0, false, None).1["rows"], json!([]));
    }
    #[test]
    fn keyboard_copy_requires_current_monitor_subscription_and_consent() {
        let h = pool(Mode::Monitor);
        h.key(
            h.arrival().unwrap(),
            Key {
                vk: 117,
                modifiers: 1,
                down: true,
                eligible: true,
            },
        );
        assert_eq!(h.page(1, 1, 0, false, None).1["rows"][0]["key"], "F6");
        let copy: Value =
            serde_json::from_str(h.read_test(true)["text"].as_str().unwrap()).unwrap();
        assert_eq!(copy[0]["key"], "F6");
        h.change(Action::Pause);
        assert_eq!(h.page(1, 1, 0, true, None).0, 410);
        assert_ne!(h.page(1, 2, 0, true, None).1["text"], "[]");
        h.maintain(Instant::now(), false);
        assert_eq!(h.page(1, 2, 0, false, None).1["rows"], json!([]));
        assert_eq!(h.page(1, 2, 0, true, None).1["text"], "[]");
    }
    #[test]
    fn learn_never_copies_keyboard_candidates() {
        let h = pool(Mode::Learn);
        h.key(
            h.arrival().unwrap(),
            Key {
                vk: 117,
                modifiers: 1,
                down: true,
                eligible: true,
            },
        );
        assert_eq!(h.read_test(false)["rows"][0]["key"], "F6");
        assert_eq!(h.read_test(true)["text"], "[]");
    }
}
#[derive(Clone, Copy, Default, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    #[default]
    All,
    Osc,
    Midi,
    Keyboard,
}

#[derive(Clone, Copy)]
pub struct Arrival {
    pub id: u64,
    generation: u64,
    at: Instant,
    wall: SystemTime,
}
#[derive(Clone, Copy, PartialEq, Serialize)]
pub struct Key {
    pub vk: u8,
    pub modifiers: u8,
    pub down: bool,
    pub eligible: bool,
}
#[derive(Clone, Copy)]
pub struct Midi {
    pub port: Uuid,
    pub connection: u64,
    pub serial: u64,
    pub bytes: [u8; 3],
    pub len: u8,
}
impl Midi {
    fn voice(self) -> u8 {
        let v = self.bytes[0] >> 4;
        if v == 9 && self.bytes[2] == 0 { 8 } else { v }
    }
    fn identity(self) -> (Uuid, u64, u64, u8, u8, Option<u8>) {
        let v = self.voice();
        (
            self.port,
            self.connection,
            self.serial,
            v,
            self.bytes[0] & 15,
            (v <= 11).then_some(self.bytes[1]),
        )
    }
}
#[derive(Clone, Copy)]
enum Data {
    Out(Output),
    Osc { peer: SocketAddr, len: usize },
    Midi(Midi),
    Key(Key),
}
impl Data {
    fn private(self) -> bool {
        matches!(
            self,
            Self::Key(_)
                | Self::Out(Output {
                    detail: Detail::Keyboard(_),
                    ..
                })
        )
    }
    fn source(self) -> Source {
        match self {
            Self::Out(_) => Source::All,
            Self::Osc { .. } => Source::Osc,
            Self::Midi(_) => Source::Midi,
            Self::Key(_) => Source::Keyboard,
        }
    }
}
#[derive(Clone)]
struct Row {
    path: Option<Arc<[Location]>>,
    arrival: Arrival,
    seq: u64,
    id: u64,
    count: u64,
    data: Data,
    payload: Arc<[u8]>,
}
impl Row {
    fn size(&self) -> usize {
        match self.data {
            Data::Out(o) => match o.detail {
                Detail::Osc(..) => self.payload.len(),
                Detail::Midi { word: Some(w), .. } => output::short_size(w),
                Detail::Midi { word: None, .. } => 0,
                Detail::Keyboard(_) => 1,
                Detail::Obs(label) => label.len(),
                Detail::Http(..) => 17,
            },
            Data::Osc { len, .. } => len.min(BYTES),
            Data::Key(_) => 4,
            Data::Midi(m) => m.len as usize,
        }
    }
    fn header(&self) -> Option<(&[u8], &[u8])> {
        let address = self.payload.split(|&v| v == 0).next()?;
        let tags = self
            .payload
            .get((address.len() + 1).next_multiple_of(4) + 1..self.size())?;
        Some((address, &tags[..tags.iter().position(|&v| v == 0)?]))
    }
    fn eligible(&self) -> bool {
        match self.data {
            Data::Out(_) => false,
            Data::Osc { len, .. } => len <= BYTES && self.header().is_some(),
            Data::Key(k) => k.eligible,
            Data::Midi(m) => m.voice() < 15,
        }
    }
    fn same(&self, other: &Self) -> bool {
        match (self.data, other.data) {
            (Data::Key(a), Data::Key(b)) => a == b,
            (Data::Midi(a), Data::Midi(b)) => a.identity() == b.identity(),
            (Data::Osc { .. }, Data::Osc { .. }) => {
                let a = &self.payload[..self.size()];
                let b = &other.payload[..other.size()];
                if a == b {
                    return true;
                }
                // Valid OSC encodings are unique except for equal Float32
                // values with different zero signs. Compare those as Exact.
                if !matches!((self.header(),other.header()),(Some((x,t)),Some((y,u))) if x==y && t==u && t.contains(&b'f'))
                {
                    return false;
                }
                let (Ok(left), Ok(right)) = (chainhub::osc::decode(a), chainhub::osc::decode(b))
                else {
                    return false;
                };
                chainhub::config::Match::Exact {
                    address: left.address,
                    arguments: left.arguments,
                }
                .accepts(&right.arguments)
            }
            _ => false,
        }
    }
    fn render(&self, now: Instant, config: Option<&chainhub::config::ValidatedConfig>) -> Value {
        let mut item = match self.data {
            Data::Out(out) => out.render(self, config),
            Data::Osc { peer, len } => self.osc(peer, len),
            Data::Midi(m) => {
                let [status, a, b] = m.bytes;
                let name = config
                    .and_then(|c| c.config().midi.inputs.iter().find(|i| i.id == m.port))
                    .map(|i| &i.name);
                let voice = match m.voice() {
                    8 => "note_off",
                    9 => "note_on",
                    10 => "poly_pressure",
                    11 => "control_change",
                    12 => "program_change",
                    13 => "channel_pressure",
                    14 => "pitch_bend",
                    _ => "system",
                };
                let value = match m.voice() {
                    12 | 13 => i32::from(a),
                    14 => i32::from(a) + (i32::from(b) << 7) - 8192,
                    _ => i32::from(b),
                };
                json!({"kind":"midi","port":m.port,"name":name,"connection":m.connection,"serial":m.serial,
                   "message":voice,"channel":(status<240).then_some((status&15)+1),"number":m.identity().5,
                   "value":(status<240).then_some(value),"release_velocity":(m.voice()==8).then_some(b),"bytes":&m.bytes[..m.len as usize]})
            }
            Data::Key(k) => {
                json!({"kind":"keyboard","key":crate::keyboard::observed_name(k.vk),"down":k.down,"modifiers":k.modifiers})
            }
        };
        if !matches!(self.data, Data::Out(_)) {
            item["dir"] = json!("IN");
            item["input"] = json!(self.arrival.id);
            item["result"] = json!("received");
        }
        item["seq"] = json!(self.seq);
        item["payload_bytes"] = json!(self.size());
        item["id"] = json!(self.id);
        item["count"] = json!(self.count);
        item["eligible"] = json!(self.eligible());
        item["timestamp_ms"] = json!(wall(self.arrival.wall));
        item["remaining_ms"] = json!(
            (self.arrival.at + MINUTE)
                .saturating_duration_since(now)
                .as_millis()
        );
        item
    }
}
fn wall(t: SystemTime) -> u128 {
    t.duration_since(UNIX_EPOCH).unwrap_or_default().as_millis()
}
struct Store {
    direction: Direction,
    rows: VecDeque<Row>,
    mode: Mode,
    source: Source,
    port: Option<Uuid>,
    session: u64,
    generation: u64,
    until: Instant,
    keys: Option<Instant>,
    paused: bool,
    cursor: u64,
    overwritten: u64,
    overflow: u64,
    excluded: u64,
    lost_base: u64,
}
#[derive(Default)]
pub struct History {
    counter_boundary: std::sync::RwLock<()>,
    capture: AtomicU8,
    outside: AtomicU64,
    ids: AtomicU64,
    active: AtomicU64,
    counter: AtomicU64,
    lost: AtomicU64,
    store: Mutex<Option<Store>>,
}
impl History {
    // Fence the generation check and increment together. A reader of the
    // history never holds this lock, and producers never wait for a reset.
    fn count(&self, generation: u64, counter: &AtomicU64) {
        if let Ok(_guard) = self.counter_boundary.try_read()
            && self.active.load(SeqCst) == generation
        {
            counter.fetch_add(1, SeqCst);
        }
    }
    // The id denotes an immutable match within one subscription. Repeated
    // samples replace values and sequence, never the matching condition.
    pub(super) fn candidate(
        &self,
        session: u64,
        subscription: u64,
        id: u64,
        now: Instant,
    ) -> Option<(Value, Option<Midi>)> {
        let row = {
            let guard = self.store.lock().unwrap();
            let s = guard.as_ref()?;
            if s.mode != Mode::Learn
                || s.session != session
                || s.generation != subscription
                || self.active.load(SeqCst) != subscription
                || now >= s.until
            {
                return None;
            }
            let r = s.rows.iter().find(|r| r.id == id)?;
            if !r.eligible()
                || now >= r.arrival.at + MINUTE
                || (matches!(r.data, Data::Key(_)) && s.keys.is_none_or(|t| now >= t))
            {
                return None;
            }
            r.clone()
        };
        let v = row.render(now, None);
        let condition = match row.data {
            Data::Out(_) => return None,
            Data::Osc { .. } => {
                json!({"kind":"osc","address":v["address"],"arguments":v["arguments"].as_array()?})
            }
            Data::Key(_) => json!({"kind":"keyboard","key":v["key"],"modifiers":v["modifiers"]}),
            Data::Midi(m) => {
                return Some((
                    json!({"kind":"midi","port":m.port,"serial":m.serial,"connection":m.connection,
                "message":v["message"],"channel":v["channel"],"number":v["number"]}),
                    Some(m),
                ));
            }
        };
        Some((condition, None))
    }
    pub fn arrival(&self) -> Option<Arrival> {
        let generation = self.active.load(SeqCst);
        (generation != 0).then(|| Arrival {
            id: self.ids.fetch_add(1, SeqCst) + 1,
            generation,
            at: Instant::now(),
            wall: SystemTime::now(),
        })
    }
    pub fn operation(&self, keyboard: bool) -> Option<Arrival> {
        let generation = self.active.load(SeqCst);
        if generation == 0 {
            return None;
        }
        let mask = self.capture.load(SeqCst);
        if mask == 0 || keyboard && mask & 4 == 0 {
            return None;
        }
        if mask & 2 == 0 {
            self.count(generation, &self.outside);
            return None;
        }
        self.arrival().filter(|a| a.generation == generation)
    }
    pub fn osc(&self, arrival: Arrival, peer: SocketAddr, packet: &[u8]) {
        self.push(
            arrival,
            Data::Osc {
                peer,
                len: packet.len(),
            },
            packet,
        )
    }
    pub fn midi(&self, arrival: Arrival, m: Midi) {
        self.push(arrival, Data::Midi(m), &[])
    }
    pub fn key(&self, arrival: Arrival, k: Key) {
        self.push(arrival, Data::Key(k), &[])
    }
    fn push(&self, arrival: Arrival, data: Data, bytes: &[u8]) {
        if self.capture.load(SeqCst) & 3 == 2 {
            self.count(arrival.generation, &self.outside);
            return;
        }
        self.insert(arrival, data, bytes, None)
    }
    fn insert(&self, arrival: Arrival, data: Data, bytes: &[u8], path: Option<Arc<[Location]>>) {
        if self.active.load(SeqCst) != arrival.generation {
            return;
        }
        let Ok(mut guard) = self.store.try_lock() else {
            self.count(arrival.generation, &self.lost);
            return;
        };
        let Some(s) = guard.as_mut() else { return };
        let now = Instant::now();
        if s.generation != arrival.generation
            || self.active.load(SeqCst) != arrival.generation
            || now >= s.until
            || now >= arrival.at + MINUTE
        {
            return;
        }
        if (if matches!(data, Data::Out(_)) {
            s.direction == Direction::In
        } else {
            s.direction == Direction::Out
        }) || (s.source != Source::All && s.source != data.source())
            || matches!(data,Data::Midi(m) if s.port.is_some_and(|id|id!=m.port))
            || (data.private() && s.keys.is_none_or(|t| now >= t))
        {
            s.excluded += 1;
            return;
        }
        let mut row = Row {
            arrival,
            seq: s.cursor + 1,
            id: s.cursor + 1,
            count: 1,
            data,
            payload: if bytes.is_empty() {
                Arc::default()
            } else {
                Arc::from(&bytes[..bytes.len().min(BYTES)])
            },
            path,
        };
        if s.mode == Mode::Learn {
            if !row.eligible()
                || (matches!(data, Data::Osc { .. }) && chainhub::osc::decode(bytes).is_err())
            {
                s.excluded += 1;
                return;
            }
            if let Some(prev) = s.rows.iter_mut().find(|v| v.same(&row)) {
                row.id = prev.id;
                row.count = prev.count + 1;
                s.cursor += 1;
                *prev = row;
                return;
            }
            if s.rows.len() == CANDIDATES {
                s.overflow += 1;
                return;
            }
        } else if s.rows.len() == ROWS {
            s.rows.pop_front();
            s.overwritten += 1;
        }
        s.cursor += 1;
        s.rows.push_back(row)
    }
    pub(super) fn disable(&self) {
        self.active.store(0, SeqCst)
    }
    pub(super) fn clear(&self) {
        self.disable();
        *self.store.lock().unwrap() = None
    }
    pub(super) fn open(
        &self,
        l: &Lease,
        session: u64,
        source: Source,
        port: Option<Uuid>,
        direction: Direction,
    ) -> u64 {
        let generation = self.counter.fetch_add(1, SeqCst) + 1;
        let mut guard = self.store.lock().unwrap();
        let boundary = self.counter_boundary.write().unwrap();
        *guard = Some(Store {
            direction,
            rows: VecDeque::with_capacity(if l.mode == Mode::Learn {
                CANDIDATES
            } else {
                ROWS
            }),
            mode: l.mode,
            source,
            port,
            session,
            generation,
            until: l.until,
            keys: l.keys.then_some(l.hard),
            paused: false,
            cursor: 0,
            overwritten: 0,
            overflow: 0,
            excluded: 0,
            lost_base: self.lost.load(SeqCst),
        });
        self.outside.store(0, SeqCst);
        self.capture.store(
            if l.mode == Mode::Learn {
                0
            } else {
                (match direction {
                    Direction::In => 1,
                    Direction::Out => 2,
                    Direction::Both => 3,
                }) | if l.keys { 4 } else { 0 }
            },
            SeqCst,
        );
        drop(guard);
        drop(boundary);
        self.active.store(generation, SeqCst);
        generation
    }
    pub(super) fn maintain(&self, now: Instant, keys: bool) {
        if let Some(s) = self.store.lock().unwrap().as_mut() {
            if !keys {
                self.capture.fetch_and(!4, SeqCst);
                s.keys = None
            }
            s.rows
                .retain(|v| now < v.arrival.at + MINUTE && (keys || !v.data.private()));
        }
    }
    pub(super) fn renew(&self, until: Instant) -> Option<Instant> {
        let mut guard = self.store.lock().unwrap();
        let s = guard.as_mut()?;
        s.until = until;
        s.rows.iter().map(|v| v.arrival.at + MINUTE).min()
    }
    pub(super) fn change(&self, action: Action) -> Reply {
        let mut guard = self.store.lock().unwrap();
        let Some(s) = guard.as_mut() else {
            return gone();
        };
        self.disable();
        let boundary = self.counter_boundary.write().unwrap();
        s.generation = self.counter.fetch_add(1, SeqCst) + 1;
        match action {
            Action::Pause => s.paused = true,
            Action::Resume => s.paused = false,
            Action::Clear | Action::Retry => {
                s.rows.clear();
                s.overwritten = 0;
                s.overflow = 0;
                s.excluded = 0;
                self.outside.store(0, SeqCst);
                s.lost_base = self.lost.load(SeqCst);
            }
            _ => unreachable!(),
        }
        drop(boundary);
        if !s.paused {
            self.active.store(s.generation, SeqCst)
        }
        (
            200,
            json!({"subscription":s.generation,"paused":s.paused,"cursor":s.cursor}),
        )
    }
    pub(super) fn page(
        &self,
        session: u64,
        subscription: u64,
        cursor: u64,
        copy: bool,
        config: Option<&chainhub::config::ValidatedConfig>,
    ) -> Reply {
        let now = Instant::now();
        let mut rows = Vec::new();
        let guard = self.store.lock().unwrap();
        let Some(s) = guard.as_ref() else {
            return gone();
        };
        if session != s.session || subscription != s.generation || now >= s.until {
            return gone();
        }
        let learn = s.mode == Mode::Learn;
        let valid = |r: &&Row| {
            now < r.arrival.at + MINUTE
                && (!r.data.private() || ((!copy || !learn) && s.keys.is_some_and(|t| now < t)))
        };
        let mut oldest = None;
        let mut bytes = 0;
        let delta = s.cursor.saturating_sub(cursor);
        rows.reserve(delta.min(s.rows.len() as u64) as usize);
        for row in s.rows.iter().filter(valid) {
            oldest = Some(oldest.map_or(row.seq, |n: u64| n.min(row.seq)));
            bytes += row.size();
            if row.seq > cursor {
                rows.push(row.clone());
            }
        }
        let (direction, paused, last, lost, overwritten, excluded, overflow) = (
            s.direction,
            s.paused,
            s.cursor,
            self.lost.load(SeqCst) - s.lost_base,
            s.overwritten,
            s.excluded,
            s.overflow,
        );
        let excluded = excluded + self.outside.load(SeqCst);
        let keys = s.keys;
        let until = s.until;
        drop(guard);
        let unavailable = if learn || copy || cursor == 0 {
            0
        } else {
            last.saturating_sub(cursor)
                .saturating_sub(rows.len() as u64)
        };
        let mut page = json!({"session":session,"subscription":subscription,"contract":"monitor_v2","direction":direction,"paused":paused,"cursor":last,"oldest":oldest,"lost":lost,"overwritten":overwritten,"excluded":excluded,"overflow":overflow,"unavailable":unavailable,"bytes":bytes,"server_ms":wall(SystemTime::now()),"ttl_ms":until.saturating_duration_since(now).as_millis(),"keys_ms":keys.map_or(0,|t|t.saturating_duration_since(now).as_millis())});
        if !learn {
            rows.reverse()
        }
        let values = rows
            .iter()
            .map(|r| r.render(now, config))
            .collect::<Vec<_>>();
        if copy {
            page["text"] = json!(serde_json::to_string(&values).unwrap());
        } else {
            page["rows"] = Value::Array(values)
        }
        let end = Instant::now();
        if end >= until
            || keys.is_some_and(|t| end >= t)
            || rows.iter().any(|r| end >= r.arrival.at + MINUTE)
            || self
                .store
                .lock()
                .unwrap()
                .as_ref()
                .is_none_or(|s| s.generation != subscription)
        {
            return gone();
        }
        (200, page)
    }
}
