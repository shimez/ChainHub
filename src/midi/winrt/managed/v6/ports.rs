use super::super::watch::{Recovery, Source};
use super::*;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Query {
    format: String,
    base: Base,
    inputs: Vec<Uuid>,
    outputs: Vec<Uuid>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Connect {
    format: String,
    generation: u64,
    revision: String,
    id: Uuid,
    token: Option<Uuid>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Ref {
    kind: String,
    keep: Option<String>,
    token: Option<Uuid>,
}
#[derive(Clone)]
pub(super) struct Pick {
    pub(super) key: Key,
    pub(super) epoch: u64,
    pub(super) ble_epoch: u64,
    pub(super) expires: Instant,
}
pub(super) type Selections = HashMap<Uuid, Pick>;
#[derive(Default)]
pub(super) struct Search {
    pub(super) tokens: HashMap<Uuid, (Uuid, Pick)>,
    pub(super) revision: String,
}
fn candidate(s: &State, row: &Row, saved: Option<&Key>) -> Option<Key> {
    let mut key = if let Some(k) = saved
        && matches!(k.proof, Proof::UsbGroup(_))
        && k.direction == row.key.direction
        && k.id == row.key.id
    {
        // An absent sibling must not turn an existing group into a
        // legacy USB or manual choice, even after a partial read.
        let mut observed = row.key.clone();
        observed.proof = Proof::UsbGroup(row.group_proof()?);
        observed
    } else {
        row.usb_candidate(&s.inventory.lane(row.key.direction).rows)?
    };
    if key.proof == Proof::Manual
        && let Some(container) = row.container
        && let Some(d) = s
            .inventory
            .devices
            .iter()
            .find(|d| d.container == container)
    {
        let mut candidate = key.clone();
        candidate.proof = Proof::Ble {
            aep: d.id.clone(),
            address: d.address,
            container,
        };
        if !d.connected || !d.paired {
            return None;
        }
        match s.inventory.check(&candidate) {
            Some(Match::Available) => key = candidate,
            Some(Match::Review) => (), // non-public address: session-only selection
            _ => return None,
        }
    }
    (s.inventory.check(&key) == Some(Match::Available)).then_some(key)
}
impl Editor {
    // Selection is by the applied logical ID and direction only. A missing
    // binding has no lease, even when an unrelated port happens to be ready.
    pub(super) fn active_stamp(
        &self,
        s: &State,
        id: Uuid,
        dir: Direction,
    ) -> Option<super::super::Stamp> {
        if !self.active.raw.midi.enabled
            || matches!(
                self.active.bindings.get(&id),
                None | Some(Binding::Reselect)
            )
        {
            return None;
        }
        s.leases
            .values()
            .find(|l| l.reg.id == id && l.reg.key.direction == dir && s.current(l.stamp))
            .map(|l| l.stamp)
    }
    pub(super) fn devices(&mut self, q: Query, deadline: Instant) -> Check<Value> {
        let disk = self.base(&q.format, &q.base)?;
        for ids in [&q.inputs, &q.outputs] {
            if ids.len() > 16 || ids.iter().any(Uuid::is_nil) {
                return Err(Error::Invalid);
            }
        }
        self.search = Search {
            revision: disk.revision,
            ..Default::default()
        };
        let mut scope = discovery::Scope::new(self.manager.clone());
        scope.deadline = deadline;
        let issues = self.acquire([true; 3], deadline - Duration::from_millis(250));
        let mut warning = issues.into_iter().flatten().next();
        let expires = Instant::now() + Duration::from_secs(120);
        let mut list = vec![];
        let snapshots = self.manager.edit(|s, _| {
            let mut rows = vec![];
            let bt = s.inventory.get(Source::Bluetooth);
            let ble_epoch = bt.discovery;
            let bluetooth = issues[Source::Bluetooth.index()].is_none() && bt.usable();
            if !bluetooth {
                warning.get_or_insert(discovery::Issue::Bluetooth);
            }
            for dir in [Input, Output] {
                let lane = s.inventory.lane(dir);
                if issues[Source::Midi(dir).index()].is_some() || !lane.usable() {
                    warning.get_or_insert(discovery::Issue::Failed);
                    continue;
                }
                for (i, row) in lane.rows.iter().enumerate() {
                    if !bluetooth && (row.key.ble() || row.key.proof == Proof::Manual) {
                        continue;
                    }
                    if row.key.proof == Proof::Manual
                        && row.container.is_some_and(|id| {
                            s.inventory
                                .devices
                                .iter()
                                .any(|a| a.container == id && a.kind != AddressType::Public)
                        })
                    {
                        warning.get_or_insert(discovery::Issue::Identity);
                    }
                    let saved = disk.model.bindings.values().find_map(|b| match b {
                        Binding::Auto(k) if k.direction == dir && k.id == row.key.id => Some(k),
                        _ => None,
                    });
                    let Some(key) = candidate(s, row, saved) else {
                        continue;
                    };
                    let used = s
                        .leases
                        .values()
                        .find(|l| s.lease_conflicts(l, &key))
                        .map(|l| l.reg.id);
                    rows.push((
                        i,
                        used,
                        Pick {
                            key,
                            epoch: lane.discovery,
                            ble_epoch,
                            expires,
                        },
                    ));
                }
            }
            rows
        });
        let failed = scope.finish();
        if failed.contains(&true) {
            warning.get_or_insert(discovery::Issue::Unconfirmed);
        }
        for (i, used, pick) in snapshots {
            let key = &pick.key;
            let dir = key.direction;
            if failed[Source::Midi(dir).index()]
                || failed[Source::Bluetooth.index()] && (key.ble() || key.proof == Proof::Manual)
            {
                continue;
            }
            let ids = if dir == Input { &q.inputs } else { &q.outputs };
            let registered = disk.model.bindings.iter().find_map(|(id, b)| {
                matches!(b,Binding::Auto(k) if k.registered_as(key)).then_some(*id)
            });
            let name = self
                .manager
                .edit(|s, _| self.port_name(s, key).cloned())
                .unwrap_or_else(|| "名称未取得".into());
            let new_id = Uuid::new_v4();
            let tokens = ids
                .iter()
                .copied()
                .chain([new_id])
                .map(|id| {
                    let token = Uuid::new_v4();
                    self.search.tokens.insert(token, (id, pick.clone()));
                    (id, token)
                })
                .collect::<HashMap<_, _>>();
            list.push(json!({"input":dir==Input,"name":name,"index":i+1,"token":Uuid::new_v4(),
                "tokens":tokens,"newId":new_id,"registered":registered,"usedBy":used,"generation":self.generation,
                "binding":{"kind":if key.proof==Proof::Manual{"manual"}else{"auto"}}}));
        }
        if let Some(issue) = warning {
            let Some(first) = list.first_mut() else {
                return Err(Error::Discovery(issue));
            };
            first["warning"] = json!(issue.description().2);
            first["warning_code"] = json!(issue.description().1);
        }
        Ok(Value::Array(list))
    }
    fn pick(&self, rev: &str, id: Uuid, dir: Direction, token: Uuid) -> Check<Pick> {
        let (target, pick) = self.search.tokens.get(&token).ok_or(Error::Selection)?;
        if self.search.revision != rev || *target != id || pick.key.direction != dir {
            return Err(Error::Selection);
        }
        Ok(pick.clone())
    }
    pub(super) fn resolve(
        &self,
        old: &Disk,
        id: Uuid,
        dir: Direction,
        text: &str,
        picks: &mut Selections,
    ) -> Check<Binding> {
        let r: Ref = serde_json::from_str(text)?;
        let existing = old.model.raw.midi.devices().find(|(_, d)| d.id == id);
        if existing.is_some_and(|(input, _)| direction(input) != dir) {
            return Err(Error::Invalid);
        }
        let binding = match (r.keep, r.token) {
            (Some(reference), None)
                if existing.is_some() && reference == keep(self.salt, &old.revision, id, dir) =>
            {
                old.model.bindings[&id].clone()
            }
            (None, Some(token)) => {
                let p = self.pick(&old.revision, id, dir, token)?;
                let b = if p.key.proof == Proof::Manual {
                    Binding::Manual
                } else {
                    Binding::Auto(p.key.clone())
                };
                picks.insert(id, p);
                b
            }
            _ => return Err(Error::Selection),
        };
        if binding.kind() != r.kind {
            return Err(Error::Invalid);
        }
        Ok(binding)
    }
    pub(super) fn verify(&self, s: &State, picks: &Selections) -> Check<()> {
        for (id, p) in picks {
            if Instant::now() >= p.expires
                || s.inventory.lane(p.key.direction).discovery != p.epoch
                || (p.key.ble() || p.key.proof == Proof::Manual)
                    && s.inventory.get(Source::Bluetooth).discovery != p.ble_epoch
                || s.inventory.check(&p.key) != Some(Match::Available)
                || !s.inventory.lane(p.key.direction).rows.iter().any(|r| {
                    r.key.id == p.key.id && candidate(s, r, Some(&p.key)).as_ref() == Some(&p.key)
                })
                || s.leases
                    .values()
                    .any(|l| s.lease_conflicts(l, &p.key) && (l.reg.id != *id || l.invalid))
            {
                return Err(Error::Selection);
            }
        }
        Ok(())
    }
    pub(super) fn manual(&self, model: &Model, picks: &Selections) -> HashMap<Uuid, Registration> {
        // Keep a live port, never a pending or previously consumed selection.
        let mut manual = self.manager.edit(|s, _| {
            s.leases
                .values()
                .filter(|l| {
                    s.current(l.stamp)
                        && l.reg.key.proof == Proof::Manual
                        && model.bindings.get(&l.reg.id) == Some(&Binding::Manual)
                })
                .map(|l| {
                    (
                        l.reg.id,
                        Registration {
                            selection: None,
                            ..l.reg.clone()
                        },
                    )
                })
                .collect::<HashMap<_, _>>()
        });
        for (&id, p) in picks {
            if p.key.proof == Proof::Manual {
                manual.insert(
                    id,
                    Registration {
                        id,
                        key: p.key.clone(),
                        selection: Some(
                            self.manager
                                .edit(|s, _| s.inventory.lane(p.key.direction).selection),
                        ),
                    },
                );
            }
        }
        manual
    }
    pub(super) fn connect(&mut self, c: Connect) -> Check<Value> {
        let disk = self.base(
            &c.format,
            &Base {
                generation: c.generation,
                revision: c.revision,
            },
        )?;
        if self.pending.is_some() || disk.model != self.active || !self.active.raw.midi.enabled {
            return Err(Error::Conflict);
        }
        let id = c.id;
        let dir = self
            .active
            .raw
            .midi
            .devices()
            .find_map(|(input, d)| (d.id == id).then_some(direction(input)))
            .ok_or(Error::Invalid)?;
        let mut picks = Selections::new();
        match (&self.active.bindings[&id], c.token) {
            (Binding::Manual, Some(token)) => {
                let p = self.pick(&disk.revision, id, dir, token)?;
                if p.key.proof != Proof::Manual {
                    return Err(Error::Invalid);
                }
                picks.insert(id, p);
            }
            (Binding::Auto(_), None) => (),
            _ => return Err(Error::Invalid),
        }
        self.recheck(&picks)?;
        let regs = self
            .active
            .registrations(&self.manual(&self.active, &picks))?;
        let reg = regs
            .into_iter()
            .find(|r| r.id == id)
            .ok_or(Error::Invalid)?;
        self.manager.edit(|s, _| {
            self.verify(s, &picks)?;
            if s.regs
                .iter()
                .any(|r| r.id != id && r.key.overlaps(&reg.key))
            {
                return Err(Error::Conflict);
            }
            if s.leases
                .values()
                .any(|l| l.reg.id == id && (l.invalid || l.phase != Phase::Ready))
            {
                return Err(Error::Conflict);
            }
            let mut sources = vec![Source::Midi(dir)];
            if reg.key.ble() {
                sources.push(Source::Bluetooth)
            }
            if sources
                .iter()
                .any(|&src| s.inventory.get(src).recovery == Recovery::Unconfirmed)
            {
                return Err(Error::Conflict);
            }
            for src in sources {
                if s.inventory.get(src).recovery == Recovery::Retryable && !s.retry_watch(src) {
                    return Err(Error::Conflict);
                }
            }
            if let Some((&serial, _)) = s
                .leases
                .iter()
                .find(|(_, l)| l.reg.id == id && l.reg.key != reg.key)
            {
                s.invalidate(serial)
            }
            s.regs.retain(|r| r.id != id);
            s.regs.push(reg);
            s.refresh_cycles();
            Self::transfer(s, &picks);
            s.retry.remove(&id);
            Ok(())
        })?;
        if let Some(token) = c.token {
            self.search.tokens.remove(&token);
        }
        Ok(json!({"requested":true}))
    }
    #[cfg(test)]
    pub(super) fn status(&self) -> Value {
        json!({"generation":self.generation,"phase":"隔離設定・制御端点","midi":self.midi_status(),
                "obs":{"state":if self.active.raw.obs.enabled{"disconnected"}else{"disabled"}},
                "receiving":false,"busy":false,"disk_result":"validated","received":0,"invalid":0,"log_drops":0,"active":0})
    }
    pub(super) fn midi_status(&self) -> Value {
        self.manager.edit(|s,_|{
            let devices=self.active.raw.midi.devices().map(|(input,d)|{
                let lease=s.leases.values().find(|l|l.reg.id==d.id);
                let binding=&self.active.bindings[&d.id];
                let lane=s.inventory.lane(direction(input));
                let ble=matches!(binding,Binding::Auto(k) if k.ble());
                let bt=s.inventory.get(Source::Bluetooth);
                let isolated=lane.recovery==Recovery::Unconfirmed||ble&&bt.recovery==Recovery::Unconfirmed;
                let (state,state_code)=if isolated||lease.is_some_and(|l|l.quarantine.is_some()){("隔離中","quarantined")}
                    else if *binding==Binding::Reselect{("初回再選択が必要","reselect")}
                    else if !self.active.raw.midi.enabled{("無効","disabled")}
                    else if matches!(binding,Binding::Auto(k) if matches!(k.proof,Proof::UsbGroup(_))) && lane.uncertain && lane.fault.is_none(){("識別を確認中","checking")}
                    else if let Some(l)=lease{
                        if l.invalid{("停止中","stopping")}else if self.active_stamp(s,d.id,direction(input)).is_some(){("接続済み","ready")}else{("接続中","connecting")}
                    }else if lane.fault.is_some()||ble&&bt.fault.is_some(){("接続失敗（監視）","watch_failed")}
                    else if s.regs.iter().find(|r|r.id==d.id).is_some_and(|r|s.leases.values().any(|l|s.lease_conflicts(l,&r.key))){("安全のため接続保留","safety_hold")}
                    else if matches!(binding,Binding::Auto(k) if matches!(k.proof,Proof::UsbGroup(_)) && s.inventory.check(k)==Some(Match::Missing)){("再接続待ち","reconnect_wait")}
                    else if let Some(r)=s.retry.get(&d.id).filter(|r|r.fault.is_some()){
                        match r.fault.map(|f|f.reason){
                            Some(super::super::Reason::Access)=>("接続失敗（アクセス権を確認）","access_denied"),
                            Some(super::super::Reason::Busy)=>("占有中","occupied"),
                            _ if r.until.is_some()=>("接続失敗（再試行待ち）","retry_wait"),
                            _=>("接続失敗","failed")
                        }
                    }
                    else if let Binding::Auto(k)=binding{match s.inventory.check(k){
                        Some(Match::Offline)=>("Windows の接続復帰待ち","windows_wait"),
                        Some(Match::Ambiguous)=>("候補が複数","ambiguous"),
                        Some(Match::Review) if matches!(&k.proof,Proof::UsbGroup(g) if lane.rows.iter().any(|r|
                            (r.key.id.eq_ignore_ascii_case(&k.id) || (r.usb.ump.as_ref()==Some(&g.ump) && r.usb.group==Some(g.group)))
                            && r.group_proof().is_some_and(|b|b!=*g || r.key.id!=k.id)))=>("再選択が必要","port_changed"),
                        Some(Match::Review)=>("識別情報不足","identity_missing"),
                        _=>("未接続","disconnected")
                    }}else{("手動選択が必要","manual")};
                let name=lease.and_then(|l|self.port_name(s,&l.reg.key)).or_else(||match binding{
                    Binding::Auto(k) if s.inventory.check(k)==Some(Match::Available)=>self.port_name(s,k),
                    _=>None
                });
                let stats=s.stats.get(&d.id);
                // Like input loss, reservation peaks belong to the live connection.
                let usage=lease.and_then(|l|l.input_slots.as_ref()).map(|slots|slots.usage());
                let thru=input.then(||{
                    let mut flow=stats.cloned().unwrap_or_default();
                    flow.peak=usage.map_or(0,|(_,peak)|peak);
                    flow
                });
                json!({"id":d.id,"state":state,"state_code":state_code,"port":name,"connection":lease.map(|l|l.stamp.connection),
                    "retry":matches!(binding,Binding::Auto(_))&&lease.is_none()&&!isolated,
                    "bluetooth":ble,
                    "input_used":usage.map(|(used,_)|used),"input_limit":input.then_some(crate::midi::CAP),
                    "cycle":s.cycles.get(&d.id),
                    "sysex":stats.map_or(0,|x|x.sysex),"undefined":stats.map_or(0,|x|x.undefined),
                    "invalid":stats.map_or(0,|x|x.invalid),"driver_errors":stats.map_or(0,|x|x.driver_errors),
                    "stale_input":input.then(||stats.map_or(0,|x|x.stale_input)),
                    "ok":stats.map_or(0,|x|x.ok),"failed":stats.map_or(0,|x|x.failed),
                    "lost":lease.map_or(0,|l|l.lost.load(std::sync::atomic::Ordering::Relaxed)),
                    "peak":thru.as_ref().or(stats).map_or(0,|x|x.peak),"unsupported":stats.map_or(0,|x|x.unsupported),
                    "thru":thru,
                    "error":s.retry.get(&d.id).and_then(|r|r.fault).or(lane.fault).or(if ble{bt.fault}else{None}).map(|f|{
                        let code=f.code.map_or(String::new(),|c|format!(" 0x{c:08X}"));
                        format!("{:?} / {:?}{code}",f.stage,f.reason)
                    })})
            }).collect::<Vec<_>>();
            let mut status=json!({"devices":devices,"action_error":s.last_error,"generation":self.generation,"owners":s.leases.len(),
                "trigger_peak":s.router.as_ref().map_or(0,|r|r.peak),"roots_lost":s.router.as_ref().map_or(0,|r|r.roots_lost),
                "isolated":s.leases.values().filter(|l|l.quarantine.is_some()).count(),
                "trigger_lost":s.drops.starts,"action_rejected":s.drops.action,"forward":s.drops.forward,"unknown":s.drops.forward_unknown});
            if let Some(detail)=&s.last_detail{status["action_detail"]=detail.clone();}
            status
        })
    }
    fn port_name<'a>(&'a self, s: &'a State, key: &Key) -> Option<&'a String> {
        #[cfg(test)]
        if let Some(name) = self.names.get(&(key.direction, key.id.clone())) {
            return Some(name);
        }
        s.inventory.lane(key.direction).names.get(&key.id)
    }
}
