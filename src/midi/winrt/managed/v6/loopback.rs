//! Single-shot management transactions. No port handles or polling loop.
use super::*;
use journal::{Exclusive, Journal, Phase, Record, clock};
use std::sync::atomic::{AtomicBool, Ordering};
mod api;
mod cli;
mod journal;
#[cfg(test)]
mod tests;
pub(super) use api::Control;
type Fallible<T> = Result<T, &'static str>;
const RECORD: &str = "管理記録を確認できません。原本を保全し、公式ツールで確認してください。";
const CONFLICT: &str =
    "端点・操作・設定の競合または結果不明です。公式ツールで確認後、再確認してください。";
const REFERENCED: &str = "登録・参照を解除して保存・適用し、処理と接続の終了を確認してください。";
const IN_USE: &str =
    "ペアは使用中です。削除要求は送信していません。使用を終了し、再確認してください。";
const NOT_RELEASED: &str =
    "接続の解放を確認できません。削除要求は送信していません。接続状態を再確認してください。";
const USAGE_UNKNOWN: &str =
    "使用状態を取得できません。削除要求は送信していません。公式ツールで確認してください。";
const DELETE_UNKNOWN: &str =
    "削除要求を発行しましたが結果は不明です。再発行せず公式ツールで確認してください。";
const NAMES: [&str; 2] = ["ChainHubInternal", "ChainHubExternal"];
const TRANSPORT: &str = "942bf02d-93c0-4ea8-b03e-d51156ca75e1";
pub(super) fn recorded(dir: &Path) -> bool {
    !matches!(dir.join(journal::NAME).try_exists(), Ok(false))
}
fn endpoint(a: bool, input: bool) -> String {
    let side = if a { "A" } else { "B" };
    let suffix = if input {
        "0_0#{504be32c-ccf6-4d2c-b73f-6f8b3747e22b}"
    } else {
        "1_0#{6dc23320-ab33-4ce4-80d4-bbb3ebbf2814}"
    };
    format!(r"\\?\SWD#MMDEVAPI#MIDIU_LOOP_{side}_CHAINHUB_{suffix}")
}
fn standard(id: &str) -> bool {
    id.to_ascii_uppercase().contains("_CHAINHUB_")
}
#[derive(PartialEq, Eq, Clone)]
struct Snapshot {
    ids: Vec<Uuid>,
    pair: Option<Uuid>,
}
impl Snapshot {
    fn added_only(&self, before: &[Uuid], id: Uuid) -> bool {
        self.pair == Some(id)
            && self.ids.len() == before.len() + 1
            && !before.contains(&id)
            && self.ids.contains(&id)
            && before.iter().all(|old| self.ids.contains(old))
    }
}
trait Backend {
    fn inspect(&self, old: Option<Uuid>) -> Fallible<Snapshot>;
    fn create(&self) -> Fallible<Uuid>;
    fn idle(&self) -> Fallible<()>;
    fn remove(&self, id: Uuid) -> Fallible<()>;
}
fn targets(model: &Model, pair: Option<Uuid>) -> Fallible<Vec<(Uuid, String)>> {
    let mut found = vec![];
    for (id, b) in &model.bindings {
        let Binding::Auto(k) = b else { continue };
        match k.proof {
            Proof::Loop { pair: p, a }
                if Some(p) == pair && k.id == endpoint(a, k.direction == Input) =>
            {
                found.push((*id, k.id.clone()))
            }
            Proof::Loop { pair: p, .. } if Some(p) == pair => return Err(CONFLICT),
            _ if standard(&k.id) => return Err(CONFLICT),
            _ => (),
        }
    }
    found.sort();
    Ok(found)
}
fn compatible(r: &Record, d: &Disk) -> Fallible<()> {
    if r.revision != d.revision || targets(&d.model, r.pair)? != r.targets {
        return Err(CONFLICT);
    }
    Ok(())
}
// A save from an older binary cannot advance this checkpoint. Never infer
// target membership later from an unexplained change of revision.
pub(super) fn saved(dir: &Path, old: &Disk, new: &str) {
    let Ok(mut j) = Journal::load(dir) else {
        return;
    };
    if j.r.phase != Phase::Active || compatible(&j.r, old).is_err() {
        return;
    }
    let Ok(d) = Disk::load(dir) else { return };
    let Ok(ids) = targets(&d.model, j.r.pair) else {
        return;
    };
    if d.revision == new {
        j.r.revision = d.revision;
        j.r.targets = ids;
        let _ = j.publish(Phase::Active);
    }
}
fn rewrite(d: &Disk, r: &Record, new: Uuid) -> Fallible<Vec<u8>> {
    compatible(r, d)?;
    if r.targets.is_empty() {
        return Ok(d.bytes.clone());
    }
    // Borrow just the validated binding spans. Re-serializing the whole JSON
    // could change unrelated numeric tokens, escape sequences or formatting.
    #[derive(Deserialize)]
    struct Root<'a> {
        #[serde(borrow)]
        midi: Arrays<'a>,
    }
    #[derive(Deserialize)]
    struct Arrays<'a> {
        #[serde(borrow)]
        inputs: Vec<Row<'a>>,
        #[serde(borrow)]
        outputs: Vec<Row<'a>>,
    }
    #[derive(Deserialize)]
    struct Row<'a> {
        id: Uuid,
        #[serde(borrow)]
        binding: &'a RawValue,
    }
    #[derive(Deserialize)]
    struct Bound<'a> {
        #[serde(borrow)]
        identity: Identity<'a>,
    }
    #[derive(Deserialize)]
    struct Identity<'a> {
        #[serde(borrow)]
        association: &'a RawValue,
    }
    let doc: Root<'_> = serde_json::from_slice(&d.bytes).map_err(|_| RECORD)?;
    let mut b = d.bytes.clone();
    let mut changes = 0;
    for row in doc.midi.inputs.into_iter().chain(doc.midi.outputs) {
        if r.targets.iter().any(|(id, _)| row.id == *id) {
            let bound: Bound<'_> = serde_json::from_str(row.binding.get()).map_err(|_| RECORD)?;
            let raw = bound.identity.association.get();
            if raw != format!("\"{}\"", r.pair.ok_or(CONFLICT)?) {
                return Err(CONFLICT);
            }
            let start = raw.as_ptr() as usize - d.bytes.as_ptr() as usize + 1;
            b[start..start + 36].copy_from_slice(new.to_string().as_bytes());
            changes += 1
        }
    }
    let m = Model::disk(&b).map_err(|_| CONFLICT)?;
    if changes != r.targets.len() || targets(&m, Some(new))? != r.targets || m.raw != d.model.raw {
        return Err(CONFLICT);
    }
    Ok(b)
}
struct Transaction<'a> {
    journal: Journal<'a>,
    backend: &'a dyn Backend,
    stop: &'a AtomicBool,
}
impl Transaction<'_> {
    fn check_idle(&self) -> Fallible<()> {
        self.backend.idle().map_err(|reason| match reason {
            CONFLICT => IN_USE,
            REFERENCED => NOT_RELEASED,
            _ => USAGE_UNKNOWN,
        })
    }
    fn guard(&self, revision: &str) -> Fallible<()> {
        self.journal.check()?;
        if self.stop.load(Ordering::Acquire)
            || Disk::load(self.journal.dir).map_err(|_| CONFLICT)?.revision != revision
        {
            return Err(CONFLICT);
        }
        Ok(())
    }
    fn create(
        &mut self,
        d: &Disk,
        first: &Snapshot,
        initial: bool,
        now: (u64, u64),
    ) -> Fallible<()> {
        let r = &self.journal.r;
        if first.pair.is_some() {
            return Err(CONFLICT);
        }
        if initial {
            if r.phase != Phase::Unmanaged || !targets(&d.model, None)?.is_empty() {
                return Err(CONFLICT);
            }
        } else {
            compatible(r, d)?;
            if r.phase != Phase::Active
                || r.pair.is_none()
                || r.response != r.pair
                || !new_boot(r, now)
            {
                return Err(CONFLICT);
            }
        }
        if self.backend.inspect(r.pair)? != *first {
            return Err(CONFLICT);
        }
        self.guard(&d.revision)?;
        let j = &mut self.journal;
        j.r.operation = Uuid::new_v4();
        j.r.observed = now.0;
        j.r.boot = now.1;
        j.r.revision = d.revision.clone();
        j.r.before = first.ids.clone();
        j.r.response = None;
        j.r.uncertain = true;
        j.publish(Phase::Creating)?;
        self.guard(&d.revision)?;
        let id = self.backend.create()?;
        let j = &mut self.journal;
        if id.is_nil() || j.r.before.contains(&id) || Some(id) == j.r.pair {
            return Err(CONFLICT);
        }
        j.r.response = Some(id);
        j.r.uncertain = false;
        if let Err(e) = j.publish(Phase::Verifying) {
            // Preserve the same successful response even on replace failure.
            let _ = j.preserve_response();
            return Err(e);
        }
        for _ in 0..3 {
            self.guard(&d.revision)?;
            match self.backend.inspect(Some(id)) {
                Ok(s) if s.pair == Some(id) => return self.finish(d, &s),
                Ok(s) if s.pair.is_none() => std::thread::sleep(Duration::from_millis(150)),
                _ => return Err(CONFLICT),
            }
        }
        Err(CONFLICT)
    }
    fn finish(&mut self, d: &Disk, s: &Snapshot) -> Fallible<()> {
        let r = &self.journal.r;
        let id = r.response.ok_or(CONFLICT)?;
        if !matches!(r.phase, Phase::Verifying | Phase::Pending)
            || r.uncertain
            || !s.added_only(&r.before, id)
            || r.operation.is_nil()
        {
            return Err(CONFLICT);
        }
        self.guard(&d.revision)?;
        if r.phase == Phase::Verifying {
            let bytes = rewrite(d, r, id)?;
            let next = startup::revision(&bytes).map_err(|_| RECORD)?;
            self.journal.r.next = Some(next.clone());
            self.journal.publish(Phase::Pending)?;
            if next != d.revision {
                if !self
                    .backend
                    .inspect(Some(id))?
                    .added_only(&self.journal.r.before, id)
                {
                    return Err(CONFLICT);
                }
                store::save(self.journal.dir, d, &bytes, Inject::None, || {
                    self.journal.check().map_err(|_| Error::Conflict)?;
                    if self.stop.load(Ordering::Acquire) {
                        return Err(Error::Busy);
                    }
                    Ok(())
                })
                .map_err(|_| RECORD)?;
            }
        }
        let disk = Disk::load(self.journal.dir).map_err(|_| RECORD)?;
        let j = &mut self.journal;
        if j.r.next.as_ref() != Some(&disk.revision)
            || targets(&disk.model, Some(id))? != j.r.targets
        {
            return Err(CONFLICT);
        }
        j.r.revision = disk.revision;
        j.r.next = None;
        j.r.pair = Some(id);
        j.publish(Phase::Active)
    }
    fn remove(&mut self, d: &Disk, s: &Snapshot, absent: bool) -> Fallible<()> {
        let r = &self.journal.r;
        let id = r.response.or(r.pair);
        if !removable(r, s, absent) || self.backend.inspect(id)? != *s {
            return Err(CONFLICT);
        }
        if !absent {
            self.check_idle()?
        }
        self.guard(&d.revision)?;
        let j = &mut self.journal;
        j.preserve()?;
        let previous = j.r.clone();
        j.r.operation = Uuid::new_v4();
        j.r.uncertain = !absent;
        j.publish(Phase::Retiring)?;
        if !absent {
            // Retiring is durable before dispatch. Only a proven non-dispatch
            // can restore the original ownership proof, with a fresh generation.
            let preflight = || {
                if self.backend.inspect(id)? != *s {
                    return Err(CONFLICT);
                }
                self.guard(&d.revision)?;
                self.check_idle()?;
                self.guard(&d.revision)?;
                id.ok_or(CONFLICT)
            };
            let unsent = match preflight() {
                Err(reason) => Some(reason),
                Ok(id) => match self.backend.remove(id) {
                    Ok(()) => None,
                    Err(cli::NOT_STARTED) => Some(cli::NOT_STARTED),
                    Err(_) => return Err(DELETE_UNKNOWN),
                },
            };
            if let Some(reason) = unsent {
                self.journal.r = previous;
                self.journal.publish(Phase::Active)?;
                return Err(reason);
            }
            self.journal.r.uncertain = false;
            self.journal.publish(Phase::Retiring)?;
        }
        let after = self.backend.inspect(id)?;
        let remaining = s
            .ids
            .iter()
            .copied()
            .filter(|p| Some(*p) != id)
            .collect::<Vec<_>>();
        if after.pair.is_some() || after.ids != remaining {
            return Err(CONFLICT);
        }
        self.guard(&d.revision)?;
        self.journal.r = Record::default();
        self.journal.publish(Phase::Unmanaged)
    }
}
fn new_boot(r: &Record, (now, boot): (u64, u64)) -> bool {
    r.boot > 0 && boot > r.boot && now > r.observed
}
fn removable(r: &Record, s: &Snapshot, absent: bool) -> bool {
    if absent {
        r.phase != Phase::Unmanaged
            && s.pair.is_none()
            && (!r.uncertain || clock().is_ok_and(|c| new_boot(r, c)))
    } else {
        r.phase == Phase::Active
            && !r.uncertain
            && s.pair.is_some()
            && s.pair == r.pair
            && r.response == r.pair
    }
}
