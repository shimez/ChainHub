use super::*;
use std::sync::atomic::Ordering::Relaxed;

// Only the standard paired Windows transport supplies these edges.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Endpoint {
    pub pair: String,
    pub side_a: bool,
}

#[derive(Default, Serialize)]
pub(super) struct Flow {
    matched: AtomicUsize,
    suppressed: AtomicUsize,
    cycle: AtomicUsize,
    pub stale: AtomicUsize,
    pub offline: AtomicUsize,
    pub full: AtomicUsize,
    pub sent: AtomicUsize,
    pub failed: AtomicUsize,
    pub unknown: AtomicUsize,
}

// The destination and its connection are implicit in the owning FIFO;
// the source serial is process-unique. No engine receipt or wake is needed.
pub(super) struct Transfer {
    pub source: usize,
    pub input: Uuid,
    pub generation: u64,
    pub word: u32,
    pub flow: Arc<Flow>,
}
impl Ledger {
    pub(super) fn forward(&self, id: Uuid, serial: usize, msg: Short, matched: bool) {
        let Some(flow) = self.flows.get(&id) else {
            return;
        };
        if matched {
            flow.matched.fetch_add(1, Relaxed);
        }
        let Some(d) = self.settings.inputs.iter().find(|d| d.id == id) else {
            return;
        };
        let Some(output) = d.destination() else {
            return;
        };
        if matched && matches!(d.route, Some(Route::Filtered { .. })) {
            flow.suppressed.fetch_add(1, Relaxed);
        } else if self.cycles.contains_key(&id) {
            flow.cycle.fetch_add(1, Relaxed);
        } else if !self
            .jobs
            .iter()
            .any(|j| j.serial == serial && j.generation == self.generation && j.ready())
        {
            flow.stale.fetch_add(1, Relaxed);
        } else if let Some(j) = self
            .jobs
            .iter()
            .find(|j| j.id == output && !j.port.input && j.generation == self.generation)
        {
            j.forward(Transfer {
                source: serial,
                input: id,
                generation: self.generation,
                word: msg.packed(),
                flow: flow.clone(),
            });
        } else {
            flow.offline.fetch_add(1, Relaxed);
        }
    }
    pub(super) fn revoke(&self, serial: usize) {
        for out in self.jobs.iter().filter(|j| !j.port.input) {
            out.revoke(serial);
        }
    }
    pub(super) fn report_loss(&mut self, now: Instant) {
        let Some(tx) = &self.diagnostics else { return };
        if self.action_rejected > 0
            && self.last_rejection.is_none_or(|(t, n)| {
                n != self.action_rejected && now.duration_since(t) >= SECOND * 60
            })
            && tx
                .try_send(format!("action rejected={}", self.action_rejected))
                .is_ok()
        {
            self.last_rejection = Some((now, self.action_rejected));
        }
        if self
            .last_loss
            .is_some_and(|(t, _)| now.duration_since(t) < SECOND * 60)
        {
            return;
        }
        let mut total = 0;
        for f in self.flows.values() {
            total += f.full.load(Relaxed)
                + f.offline.load(Relaxed)
                + f.stale.load(Relaxed)
                + f.failed.load(Relaxed)
                + f.cycle.load(Relaxed);
        }
        let n = total as u64;
        if n != 0
            && self.last_loss.is_none_or(|(_, old)| old != n)
            && tx.try_send(format!("pass through lost={total}")).is_ok()
        {
            self.last_loss = Some((now, n));
        }
    }
    fn endpoint(&self, input: bool, d: &Device) -> Option<&Endpoint> {
        if matches!(d.binding, Binding::Manual {}) {
            return self
                .manual
                .get(&d.id)
                .filter(|p| p.input == input)?
                .endpoint
                .as_ref();
        }
        let mut ports = self
            .choices
            .iter()
            .map(|c| &c.port)
            .filter(|p| p.input == input && p.binding.identifies(&d.binding));
        let p = ports.next()?;
        if ports.next().is_some() {
            return None;
        }
        p.endpoint.as_ref()
    }
    pub(super) fn cycles_for(&self, m: &Settings) -> HashMap<Uuid, String> {
        cycles_for(m, |input, d| self.endpoint(input, d))
    }
}
fn cycles_for<'a>(
    m: &Settings,
    endpoint: impl Fn(bool, &Device) -> Option<&'a Endpoint>,
) -> HashMap<Uuid, String> {
    let mut cycles = HashMap::new();
    let mut edges = HashMap::new();
    for d in &m.inputs {
        let Some(id) = d.destination() else { continue };
        let Some(out) = m.outputs.iter().find(|o| o.id == id) else {
            continue;
        };
        let Some(end) = endpoint(false, out) else {
            continue;
        };
        let mut peers = m.inputs.iter().filter(|p| {
            endpoint(true, p).is_some_and(|e| e.pair == end.pair && e.side_a != end.side_a)
        });
        if let Some(next) = peers.next()
            && peers.next().is_none()
        {
            edges.insert(d.id, (out, next));
        }
    }
    for start in &m.inputs {
        let mut path = vec![start.name.as_str()];
        let mut current = start;
        for _ in 0..edges.len() {
            let Some(&(out, next)) = edges.get(&current.id) else {
                break;
            };
            path.extend([out.name.as_str(), next.name.as_str()]);
            if next.id == start.id {
                cycles.insert(start.id, path.join(" → "));
                break;
            }
            current = next;
        }
    }
    cycles
}
impl Midi {
    pub fn check_routes(&self, m: &Settings) -> Result<(), chainhub::config::ConfigError> {
        let cycles = self.state.lock().unwrap().cycles_for(m);
        check_cycles(m, cycles)
    }
}
#[cfg(test)]
pub(super) fn check_pairs(
    m: &Settings,
    endpoints: &HashMap<Uuid, Endpoint>,
) -> Result<(), chainhub::config::ConfigError> {
    check_cycles(m, cycles_for(m, |_, d| endpoints.get(&d.id)))
}
fn check_cycles(
    m: &Settings,
    cycles: HashMap<Uuid, String>,
) -> Result<(), chainhub::config::ConfigError> {
    for (i, d) in m.inputs.iter().enumerate() {
        if let Some(path) = cycles.get(&d.id) {
            return Err(chainhub::config::ConfigError {
                path: format!("midi.inputs[{i}].route"),
                reason: format!("Pass Through の循環：{path}。転送先を変更してください"),
                related_triggers: vec![],
            });
        }
    }
    Ok(())
}
