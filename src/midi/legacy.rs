//! The ledger outlives individual configurations. Only owners call a driver;
//! the supervisor deals in snapshots and never waits on an active owner.
//! Phase 4 reference driver and fake-gate tests only.
#[path = "thru.rs"]
mod thru;
use super::thru::{Endpoint, check_cycles, cycles_for};
use thru::{Flow, Transfer};
#[path = "action.rs"]
mod action;
use super::{Outcome, Request, Router, Short, Step, short_len};
pub use action::Receipt;
#[cfg(test)]
#[path = "tests.rs"]
pub(crate) mod tests;
#[path = "worker.rs"]
mod worker;
use chainhub::config::midi::{Binding, Device, LIMIT, Route, Settings};
use serde::Serialize;
use serde_json::{Value, json};
use std::{
    collections::{HashMap, VecDeque},
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    thread,
    time::{Duration, Instant},
};
use tokio::sync::{Notify, oneshot};
use uuid::Uuid;
use worker::*;

const CAP: usize = 256;
const SECOND: Duration = Duration::from_secs(1);
impl Midi {
    pub fn step(&self, generation: u64) -> Step {
        let mut s = self.state.lock().unwrap();
        if generation != s.generation {
            return Step::Idle;
        }
        let Ledger { router, jobs, .. } = &mut *s;
        router.as_mut().map_or(Step::Idle, |r| {
            r.step(|serial| jobs.iter().any(|j| j.serial == serial && j.ready()))
        })
    }
}
type ResultList = Result<Vec<Choice>, &'static str>;

#[derive(Clone, Debug, PartialEq, Serialize)]
struct Port {
    #[serde(skip)]
    endpoint: Option<Endpoint>,
    input: bool,
    index: u32,
    name: String,
    binding: Binding,
}
impl Port {
    fn manual(&self) -> bool {
        matches!(self.binding, Binding::Manual {})
    }
    fn overlaps(&self, other: &Self) -> bool {
        self.input == other.input
            && (self.index == other.index || self.binding.identifies(&other.binding))
    }
}

#[derive(Clone, Serialize)]
pub struct Choice {
    #[serde(flatten)]
    port: Port,
    token: Uuid,
}

trait Driver: Send + Sync {
    fn list(&self) -> Vec<Port>;
    fn open(&self, p: &Port, key: usize) -> Result<Box<dyn Handle>, u32>;
}
trait Handle {
    fn verify(&self, p: &Port) -> bool;
    fn start(&self) -> u32;
    fn stop(&self) -> u32;
    fn send(&self, word: u32) -> u32;
    fn close(&self) -> u32;
}

#[derive(Default)]
struct Ledger {
    flows: HashMap<Uuid, Arc<Flow>>,
    cycles: HashMap<Uuid, String>,
    action_rejected: u64,
    last_rejection: Option<(Instant, u64)>,
    last_loss: Option<(Instant, u64)>,
    router: Option<Router>,
    next_input: usize,
    switching: bool,
    diagnostics: Option<tokio::sync::mpsc::Sender<String>>,
    settings: Settings,
    generation: u64,
    epoch: u64,
    choices: Vec<Choice>,
    issued: Option<Instant>,
    manual: HashMap<Uuid, Port>,
    jobs: Vec<Job>,
    failures: HashMap<Uuid, Failure>,
    running: bool,
    scanning: bool,
    refresh: bool,
    rescan: Option<Instant>,
    exiting: bool,
}
struct Failure {
    code: u32,
    next: Option<Instant>,
    attempts: u32,
}

impl Ledger {
    fn target(&self, input: bool, d: &Device) -> Result<&Port, &'static str> {
        if !self.settings.enabled {
            return Err("無効");
        }
        if matches!(d.binding, Binding::Manual {}) {
            return self.manual.get(&d.id).ok_or("識別情報なし・再選択が必要");
        }
        let mut found = self
            .choices
            .iter()
            .map(|c| &c.port)
            .filter(|p| p.input == input && p.binding.identifies(&d.binding));
        let p = found.next().ok_or(if self.refresh || self.scanning {
            "確認中"
        } else {
            "未接続"
        })?;
        if found.next().is_some() {
            return Err("候補が複数・再選択が必要");
        }
        Ok(p)
    }
    fn wake_jobs(&mut self) {
        self.cycles = self.cycles_for(&self.settings);
        for j in &self.jobs {
            if !self
                .settings
                .devices()
                .any(|(i, d)| d.id == j.id && self.target(i, d) == Ok(&j.port))
                || j.generation != self.generation
            {
                if j.port.input {
                    self.revoke(j.serial);
                }
                j.cancel();
            } else if self.cycles.contains_key(&j.id) {
                self.revoke(j.serial);
            }
        }
    }
    fn reserve(&self, p: &Port) -> Result<(), &'static str> {
        let mut count = 0;
        for j in self.jobs.iter().filter(|j| j.port.input == p.input) {
            count += 1;
            if j.port.overlaps(p)
                || (j.shared.lock().unwrap().isolated && (j.port.manual() || p.manual()))
            {
                return Err("使用中・旧所有者の解放待ち");
            }
        }
        if count >= LIMIT {
            return Err("資源待ち");
        }
        Ok(())
    }
    fn snapshot(&self) -> Value {
        let rows: Vec<_> = self
            .settings
            .devices()
            .map(|(i, d)| {
                let mut v = json!({"id":d.id});
                if let Some(f) = self.flows.get(&d.id) {
                    v["thru"] = json!(**f);
                    v["cycle"] = json!(self.cycles.get(&d.id));
                }
                if let Some(j) = self.jobs.iter().find(|j| j.id == d.id) {
                    j.describe(&mut v);
                } else {
                    let reason = match self.target(i, d) {
                        Err(e) => e.to_string(),
                        Ok(p) => {
                            if let Some(f) = self.failures.get(&d.id).filter(|f| f.code != 0) {
                                format!(
                                    "{} (mock {}) {}",
                                    if f.code == 4 {
                                        "占有中"
                                    } else {
                                        "接続失敗"
                                    },
                                    f.code,
                                    if f.next.is_some() {
                                        "再試行待ち"
                                    } else {
                                        "再選択または再試行"
                                    }
                                )
                            } else {
                                self.reserve(p).err().unwrap_or("接続準備中").to_string()
                            }
                        }
                    };
                    v["state"] = json!(reason);
                }
                v
            })
            .collect();
        let r = self.router.as_ref();
        json!({"action_rejected":self.action_rejected,"devices":rows,"owners":self.jobs.len(),"isolated":self.jobs.iter().filter(|j|j.shared.lock().unwrap().isolated).count(),
            "generation":self.generation,"trigger_peak":r.map_or(0,|r|r.peak),"trigger_lost":r.map_or(0,|r|r.lost),"roots_lost":r.map_or(0,|r|r.roots_lost)})
    }
}

pub struct Midi {
    pub completed: Arc<Notify>,
    pub wake: Notify,
    state: Mutex<Ledger>,
    notify: Arc<Notify>,
    driver: Arc<dyn Driver>,
}
impl Midi {
    fn with(driver: Arc<dyn Driver>) -> Arc<Self> {
        Arc::new(Self {
            wake: Notify::new(),
            completed: Arc::default(),
            state: Mutex::default(),
            notify: Arc::default(),
            driver,
        })
    }
    pub fn snapshot(&self) -> Value {
        self.state.lock().unwrap().snapshot()
    }
    pub fn diagnostics(&self, tx: tokio::sync::mpsc::Sender<String>) {
        self.state.lock().unwrap().diagnostics = Some(tx);
    }
    pub fn pause(&self) {
        let mut s = self.state.lock().unwrap();
        s.switching = true;
        for input in [false, true] {
            for j in s.jobs.iter().filter(|j| j.port.input == input) {
                j.pause()
            }
        }
        s.router = None;
    }
    #[cfg(test)]
    fn apply(self: &Arc<Self>, generation: u64, settings: &Settings) {
        self.pause();
        self.publish(generation, settings, None)
    }
    pub fn publish(self: &Arc<Self>, generation: u64, settings: &Settings, router: Option<Router>) {
        let mut s = self.state.lock().unwrap();
        if s.exiting {
            return;
        }
        let mut manual = HashMap::new();
        for idx in 0..s.jobs.len() {
            let j = &s.jobs[idx];
            let keep = settings.enabled
                && j.generation == s.generation
                && settings.devices().any(|(input, d)| {
                    d.id == j.id
                        && input == j.port.input
                        && s.target(input, d) == Ok(&j.port)
                        && s.settings
                            .devices()
                            .any(|(old, x)| old == input && x.id == j.id && x.binding == d.binding)
                });
            let j = &mut s.jobs[idx];
            if keep && j.reuse(generation) {
                if j.port.manual() {
                    manual.insert(j.id, j.port.clone());
                }
            } else {
                j.cancel()
            }
        }
        s.switching = false;
        s.router = router;
        s.generation = generation;
        s.settings = settings.clone();
        s.flows
            .retain(|id, _| settings.inputs.iter().any(|d| d.id == *id));
        for d in &settings.inputs {
            s.flows.entry(d.id).or_default();
        }
        s.manual = manual;
        s.failures.clear();
        s.wake_jobs();
        s.refresh = settings.enabled && settings.devices().next().is_some();
        s.rescan = None;
        if s.refresh && !s.running {
            s.running = true;
            tokio::spawn(self.clone().supervise());
        }
        self.notify.notify_one();
    }
    pub fn changed(&self) {
        let mut s = self.state.lock().unwrap();
        s.epoch += 1;
        s.issued = None;
        s.manual.clear();
        s.failures.clear();
        s.wake_jobs();
        if s.running && s.settings.enabled {
            s.refresh = true;
            s.rescan = Some(Instant::now() + SECOND);
            self.notify.notify_one();
        }
    }
    pub async fn devices(self: &Arc<Self>) -> ResultList {
        let (tx, rx) = oneshot::channel();
        {
            let mut s = self.state.lock().unwrap();
            if s.exiting || s.scanning {
                return Err("列挙中です。再試行してください");
            }
            self.scan(&mut s, Some(tx));
        }
        tokio::time::timeout(SECOND * 3, rx)
            .await
            .ok()
            .and_then(Result::ok)
            .unwrap_or(Err("MIDI列挙に失敗しました"))
    }
    fn scan(self: &Arc<Self>, s: &mut Ledger, reply: Option<oneshot::Sender<ResultList>>) {
        s.scanning = true;
        s.refresh = false;
        let epoch = s.epoch;
        let this = self.clone();
        if thread::Builder::new()
            .name("midi-list".into())
            .spawn(move || {
                let list = this.driver.list();
                let mut s = this.state.lock().unwrap();
                s.scanning = false;
                let result = if s.epoch != epoch || s.exiting {
                    Err("ポート一覧を更新してください")
                } else {
                    if !s.choices.iter().map(|c| &c.port).eq(list.iter()) {
                        s.manual.clear();
                        s.issued = None;
                        s.choices = list
                            .into_iter()
                            .map(|port| Choice {
                                port,
                                token: Uuid::new_v4(),
                            })
                            .collect();
                        s.failures.clear();
                        s.wake_jobs();
                    }
                    if reply.is_some() {
                        for c in &mut s.choices {
                            c.token = Uuid::new_v4()
                        }
                        s.issued = Some(Instant::now());
                    }
                    Ok(s.choices.clone())
                };
                if let Some(tx) = reply {
                    let _ = tx.send(result);
                }
                this.notify.notify_one();
            })
            .is_err()
        {
            s.scanning = false;
        }
    }
    // A manual choice is bound to an already applied registration. It is
    // never part of the saved configuration or replayed by reapply.
    pub fn connect(
        &self,
        generation: u64,
        id: Uuid,
        token: Option<Uuid>,
    ) -> Result<(), &'static str> {
        let mut s = self.state.lock().unwrap();
        if s.exiting || s.switching || !s.settings.enabled || s.generation != generation {
            return Err("設定を再取得してください");
        }
        let (input, d) = s
            .settings
            .devices()
            .find(|(_, d)| d.id == id)
            .ok_or("未登録")?;
        if matches!(d.binding, Binding::Manual {}) {
            let p = s
                .choices
                .iter()
                .find(|c| Some(c.token) == token && c.port.input == input && c.port.manual())
                .filter(|_| s.issued.is_some_and(|t| t.elapsed() < SECOND * 120))
                .ok_or("一覧を更新して再選択してください")?
                .port
                .clone();
            if s.manual.iter().any(|(other, q)| *other != id && q == &p) {
                return Err("同じポートが登録済みです");
            }
            s.manual.insert(id, p);
            if let Some(c) = s.choices.iter_mut().find(|c| Some(c.token) == token) {
                c.token = Uuid::new_v4();
            }
            s.wake_jobs();
        } else {
            if token.is_some() {
                return Err("登録情報が異なります");
            }
            s.refresh = true;
        }
        s.failures.remove(&id);
        self.notify.notify_one();
        Ok(())
    }
    async fn supervise(self: Arc<Self>) {
        loop {
            let deadline = {
                let mut s = self.state.lock().unwrap();
                if s.jobs.is_empty()
                    && (!s.settings.enabled || s.settings.devices().next().is_none())
                {
                    s.running = false;
                    return;
                }
                self.tick(&mut s, Instant::now())
            };
            tokio::task::yield_now().await;
            if let Some(t) = deadline {
                let _ = tokio::time::timeout_at(t.into(), self.notify.notified()).await;
            } else {
                self.notify.notified().await
            }
        }
    }
    fn tick(self: &Arc<Self>, s: &mut Ledger, now: Instant) -> Option<Instant> {
        if s.rescan.is_some_and(|t| t <= now) {
            s.rescan = None;
            s.refresh = true;
        }
        let mut next = s.rescan;
        for idx in (0..s.jobs.len()).rev() {
            let j = &mut s.jobs[idx];
            if let Some(t) = j.service(now) {
                earlier(&mut next, t)
            }
            if let Some(tx) = &s.diagnostics {
                j.report(tx, now)
            }
            if j.thread.is_finished() && j.shared.lock().unwrap().released {
                let j = s.jobs.swap_remove(idx);
                let _ = j.thread.join();
                let state = j.shared.lock().unwrap();
                if j.generation == s.generation
                    && let Some(code) = state.error
                {
                    let attempts = s.failures.get(&j.id).map_or(0, |f| f.attempts + 1);
                    if attempts.is_multiple_of(4)
                        && let Some(tx) = &s.diagnostics
                    {
                        let _ = tx.try_send(format!(
                            "connection error={code} attempt={} owner={}",
                            attempts + 1,
                            j.serial
                        ));
                    }
                    let retry = !j.port.manual() && matches!(code, 1 | 2 | 4 | 5 | 6 | 7);
                    let due = retry.then(|| now + SECOND * (1u32 << attempts.min(5)).min(30));
                    s.failures.insert(
                        j.id,
                        Failure {
                            code,
                            next: due,
                            attempts,
                        },
                    );
                }
            }
        }
        if s.switching {
            return next;
        }
        // Rotate inputs when a large match spans supervisor turns.
        for _ in 0..s.jobs.len() {
            if s.router.as_ref().is_some_and(Router::busy) {
                break;
            }
            let i = s.next_input % s.jobs.len();
            s.next_input = i + 1;
            let j = &s.jobs[i];
            if let Some(msg) = j.read() {
                if msg.status < 0xf0
                    && let Some(r) = &mut s.router
                {
                    r.begin(j.id, j.serial, msg);
                } else {
                    s.forward(j.id, j.serial, msg, false);
                }
            }
        }
        if let Some(r) = &mut s.router
            && r.busy()
        {
            if let Some((id, serial, msg, matched)) = r.advance() {
                s.forward(id, serial, msg, matched);
                let r = s.router.as_mut().unwrap();
                r.dispatch(&self.wake);
                if let Some(tx) = &s.diagnostics {
                    r.report(tx, now)
                }
            }
            self.notify.notify_one();
        }
        s.report_loss(now);
        for f in s.failures.values_mut() {
            if let Some(t) = f.next {
                if t <= now {
                    s.refresh = true;
                    f.next = None;
                    f.code = 0
                } else {
                    earlier(&mut next, t)
                }
            }
        }
        if s.refresh && !s.scanning {
            self.scan(s, None)
        }
        if !s.scanning && !s.refresh && s.settings.enabled {
            for (input, d) in s.settings.devices() {
                if s.jobs.iter().any(|j| j.id == d.id)
                    || s.failures.get(&d.id).is_some_and(|f| f.code != 0)
                {
                    continue;
                }
                let Ok(p) = s.target(input, d) else { continue };
                if s.reserve(p).is_err() {
                    continue;
                }
                // Reservation and publication are serialized by the ledger.
                match Job::spawn(self, d.id, s.generation, p.clone()) {
                    Ok(job) => {
                        s.jobs.push(job);
                        earlier(&mut next, now + SECOND * 2)
                    }
                    Err(_) => {
                        s.failures.insert(
                            d.id,
                            Failure {
                                code: 7,
                                next: Some(now + SECOND),
                                attempts: 0,
                            },
                        );
                        earlier(&mut next, now + SECOND)
                    }
                }
            }
        }
        next
    }
    pub async fn shutdown(self: &Arc<Self>, deadline: Instant) -> bool {
        {
            let mut s = self.state.lock().unwrap();
            s.exiting = true;
            s.settings = Settings::default();
            s.refresh = false;
            s.rescan = None;
            s.wake_jobs();
            self.notify.notify_one();
        }
        loop {
            {
                let s = self.state.lock().unwrap();
                if s.jobs.is_empty() && !s.scanning {
                    return true;
                }
            }
            if Instant::now() >= deadline {
                return false;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    }
}
fn earlier(next: &mut Option<Instant>, t: Instant) {
    *next = Some(next.map_or(t, |old| old.min(t)));
}
