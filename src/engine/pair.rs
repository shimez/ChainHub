use super::*;

#[derive(Clone, Copy, Debug)]
pub(super) enum Pair {
    On(u32),
    Holding(Instant),
    Off(u64),
}

impl Run<'_> {
    fn receipt(&self) -> &Receipt {
        let Phase::Midi(r) = &self.phase else {
            unreachable!()
        };
        r
    }
    pub(super) fn midi_deadline(&self) -> Instant {
        match self.pair {
            Some(Pair::Holding(end)) => end,
            _ => self.receipt().deadline(),
        }
    }
}

impl<'a> Engine<'a> {
    #[cfg(test)]
    pub(crate) fn release_count(&self) -> usize {
        self.releases.len()
    }
    pub fn release_before_switch(&mut self, start: Instant, deadline: Instant, log: &mut Log) {
        let end = deadline.min(start + Duration::from_millis(100));
        self.midi.as_ref().unwrap().release_window(end);
        self.stop_midi_runs("generation end", log);
        while let Some((_, run)) = self.releases.first_key_value() {
            if Instant::now() >= end {
                break;
            }
            run.receipt().wait_until(end);
            #[cfg(test)]
            let collecting = Instant::now();
            self.collect_release(log);
            #[cfg(test)]
            PAIR_COLLECTION.set(PAIR_COLLECTION.get() + collecting.elapsed());
        }
        #[cfg(test)]
        if !PAIR_TIMING.get() {
            println!(
                "R04 S={start:?} D={deadline:?} E={end:?} before return={:?} remaining={:?}",
                Instant::now(),
                deadline.saturating_duration_since(Instant::now())
            );
        }
    }
    pub fn finish_releases(&mut self, log: &mut Log) {
        while self.collect_release(log) {}
        for (_, run) in std::mem::take(&mut self.releases) {
            let out = if run.receipt().started() {
                Outcome::Unknown
            } else {
                Outcome::Expired
            };
            self.observe_midi(&run, out);
            self.pair_error(&run, log, out, "release deadline");
        }
    }
    fn pair_error(&self, run: &Run<'_>, log: &mut Log, out: Outcome, reason: impl fmt::Display) {
        let r = run.receipt();
        let req = r.key();
        let (stage, attempt) = match run.pair.unwrap() {
            Pair::Off(id) => ("Off", id),
            Pair::On(_) => ("On", req.id),
            Pair::Holding(_) => ("release", req.id),
        };
        let text = format!(
            "Note {stage} run={} attempt={attempt} request={} connection={}: {reason}",
            req.execution,
            req.id,
            r.connection()
        );
        let detail = if stage == "Off" && req.id == attempt {
            serde_json::json!({"code":"dispatch.unsent","args":{"reason":reason.to_string()}})
        } else {
            out.diagnostic()
        };
        self.midi_error(
            run,
            log,
            serde_json::json!({"code":"midi.pair","args":{"stage":stage,"reason":detail}}),
            text,
        );
    }
    fn suspend_pair(&mut self, run: Run<'a>) {
        self.pending_midi
            .insert((run.midi_deadline(), run.key.serial), run.key);
        self.runs.insert(run.key.chain, run);
    }
    pub(super) fn finish_pair(
        &mut self,
        mut run: Run<'a>,
        out: Outcome,
        now: Instant,
        log: &mut Log,
    ) {
        let r = run.receipt();
        let req = r.key();
        #[cfg(test)]
        println!(
            "pair receive now={now:?} stage={:?} request={} execution={} config={} connection={} result={out:?}",
            run.pair,
            req.id,
            req.execution,
            req.generation,
            r.connection()
        );
        if !matches!(run.pair, Some(Pair::Holding(_))) {
            self.observe_midi(&run, out);
        }
        if out != Outcome::Success
            || req.root != run.key.chain.uuid()
            || req.execution != run.key.serial
            || req.generation != self.settings
            || !self.midi.as_ref().unwrap().current(r)
        {
            return self.pair_error(
                &run,
                log,
                out,
                if out == Outcome::Success {
                    "stale connection".into()
                } else {
                    out.to_string()
                },
            );
        }
        match run.pair.unwrap() {
            Pair::On(ms) => {
                let end = r
                    .sent_at()
                    .unwrap()
                    .checked_add(Duration::from_millis(ms.into()))
                    .expect("validated hold");
                run.pair = Some(Pair::Holding(end));
                if ms != 0 && end > now {
                    return self.suspend_pair(run);
                }
            }
            Pair::Holding(end) => {
                debug_assert!(now >= end);
            }
            Pair::Off(_) => {
                run.pair = None;
                return self.advance(run, log);
            }
        }
        if self.issue_off(&mut run, log) {
            self.suspend_pair(run);
        }
    }
    fn issue_off(&mut self, run: &mut Run<'a>, log: &mut Log) -> bool {
        let word = (run.word.unwrap() & 0x7f0f) | 0x80;
        self.wait_id = self
            .wait_id
            .checked_add(1)
            .expect("request counter exhausted");
        run.word = Some(word);
        run.observation
            .set(self.admission.history().operation(false));
        let attempt = run.receipt().key().id;
        #[cfg(test)]
        println!(
            "Off submit attempt={attempt} request={} generation={} connection={} at={:?}",
            self.wait_id,
            self.settings,
            run.receipt().connection(),
            Instant::now()
        );
        run.pair = Some(Pair::Off(attempt));
        match run.receipt().release(self.wait_id, word) {
            Ok(r) => {
                run.phase = Phase::Midi(r);
                true
            }
            Err(reason) => {
                self.observe(
                    run,
                    (
                        if reason == Midi::QUEUE_FULL {
                            "busy"
                        } else {
                            "transport"
                        },
                        "unsent",
                        None,
                    ),
                    &[],
                );
                self.pair_error(
                    run,
                    log,
                    Outcome::Disconnected,
                    format_args!("unreleased: {reason}"),
                );
                false
            }
        }
    }
    pub(super) fn stop_midi(&mut self, mut run: Run<'a>, log: &mut Log) {
        match run.pair {
            None => return self.cancel_midi(&run, log),
            Some(Pair::On(_)) => {
                let mut out = run.receipt().cancel();
                if out == Outcome::Cancelled && run.receipt().started() {
                    out = Outcome::Unknown;
                }
                self.observe_midi(&run, out);
                if out != Outcome::Success {
                    if out != Outcome::Cancelled {
                        self.pair_error(&run, log, out, out);
                    }
                    return;
                }
            }
            Some(Pair::Holding(_) | Pair::Off(_)) => {}
        }
        if !matches!(run.pair, Some(Pair::Off(_))) && !self.issue_off(&mut run, log) {
            return;
        }
        // Detached receipts have no continuation or keyboard ownership.
        run.keys.take();
        run.input = Rc::from([]);
        self.releases
            .insert((run.midi_deadline(), run.key.serial), run);
    }
    pub(super) fn stop_midi_runs(&mut self, reason: &str, log: &mut Log) {
        for key in std::mem::take(&mut self.pending_midi).into_values() {
            let run = self.runs.remove(&key.chain).unwrap();
            self.event(log, "INFO", &run, format_args!("stopped: {reason}"));
            self.stop_midi(run, log);
        }
    }
    pub(super) fn collect_release(&mut self, log: &mut Log) -> bool {
        let Some((key, out)) = self
            .releases
            .iter()
            .find_map(|(key, run)| run.receipt().result().map(|o| (*key, o)))
        else {
            return false;
        };
        let run = self.releases.remove(&key).unwrap();
        #[cfg(test)]
        println!(
            "Off retired request={} result={out:?} slots={}",
            run.receipt().key().id,
            self.releases.len()
        );
        self.observe_midi(&run, out);
        if out != Outcome::Success {
            self.pair_error(&run, log, out, out);
        } else if self.debug() {
            self.event(log, "DEBUG", &run, "Note Off released");
        }
        true
    }
}
