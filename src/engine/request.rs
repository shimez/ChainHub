use super::*;

impl<'a> Engine<'a> {
    fn http_key(&self, key: Ticket, wait: u64) -> http::Key {
        http::Key {
            session: self.session,
            generation: self.settings,
            root: key.chain,
            serial: key.serial,
            wait,
        }
    }
    pub(super) fn start_http(&mut self, mut run: Run<'a>, request: &http::Request, log: &mut Log) {
        let Some(wait) = self.wait_id.checked_add(1) else {
            self.observe(&run, ("protected", "unsent", None), &[]);
            return self.event(
                log,
                "ERROR",
                &run,
                "HTTP counter exhausted decision=stopped",
            );
        };
        self.wait_id = wait;
        let key = self.http_key(run.key, wait);
        let result = self
            .http
            .as_ref()
            .ok_or(http::Failure::Permission)
            .and_then(|pool| {
                // Recheck the originating lease even after a Wait, Loop or Call.
                if let Some(serial) = run.midi_source
                    && !self
                        .midi
                        .as_ref()
                        .is_some_and(|m| m.input_current(self.settings, serial))
                {
                    return Err(http::Failure::Permission);
                }
                pool.submit(key, self.config, request, &run.input, run.current.index())
            });
        match result {
            Ok(ticket) => {
                run.phase = Phase::Http(ticket.id(), wait);
                self.pending_http.push(ticket);
                self.runs.insert(key.root, run);
            }
            Err(e) => self.http_result(
                run,
                log,
                wait,
                http::Outcome {
                    result: Err(e),
                    started: false,
                    elapsed: Duration::ZERO,
                },
            ),
        }
    }
    pub(super) fn http_result(
        &mut self,
        mut run: Run<'a>,
        log: &mut Log,
        wait: u64,
        done: http::Outcome,
    ) {
        let Action::HttpRequest(req) = &run.current.actions[run.current.pc] else {
            return self.event(log, "ERROR", &run, "HTTP invalid position decision=stopped");
        };
        let elapsed = done.elapsed.as_millis();
        self.observe(&run, monitor::http_status(done), &[]);
        if let Some(pool) = &self.http {
            pool.record(done);
        }
        match done.result {
            Ok(status @ 200..=299) if done.started => {
                if self.debug() {
                    self.event(
                        log,
                        "DEBUG",
                        &run,
                        format_args!(
                            "HTTP generation={} wait={wait} status={status} elapsed_ms={elapsed}",
                            self.settings
                        ),
                    )
                }
                self.advance(run, log);
            }
            Err(e) => {
                let proceed = req.stop_on_failure.continues(e.class()) && !self.exiting;
                let decision = if proceed { "continued" } else { "stopped" };
                let stage = if !done.started {
                    "unsent"
                } else if matches!(e, http::Failure::Status(_)) {
                    "response"
                } else {
                    "unknown"
                };
                self.event(log,"ERROR",&run,format_args!("HTTP generation={} wait={wait} stage={stage} reason={e:?} elapsed_ms={elapsed} decision={decision}",self.settings));
                if proceed {
                    run.current.pc += 1;
                    self.schedule(run, log)
                }
            }
            _ => self.event(
                log,
                "ERROR",
                &run,
                "HTTP inconsistent terminal decision=stopped",
            ),
        }
    }
    pub fn http_deadline(&self) -> Option<Instant> {
        self.pending_http.iter().map(http::Ticket::deadline).min()
    }
    pub fn poll_http(&mut self, log: &mut Log) -> bool {
        let Some((i, done)) = self
            .pending_http
            .iter()
            .enumerate()
            .find_map(|(i, t)| t.poll().map(|d| (i, d)))
        else {
            return false;
        };
        let ticket = self.pending_http.swap_remove(i);
        let Some(current) = self.runs.get(&ticket.key.root) else {
            return true;
        };
        let Phase::Http(id, wait) = current.phase else {
            return true;
        };
        if ticket.id() != id {
            return true;
        }
        let run = self.runs.remove(&ticket.key.root).unwrap();
        if ticket.key != self.http_key(run.key, wait)
            || self.exiting
            || !matches!(run.current.actions.get(run.current.pc),Some(Action::HttpRequest(r)) if ticket.matches_request(self.config,r))
        {
            self.observe(&run, ("unknown", "unknown", None), &[]);
            self.event(log, "ERROR", &run, "HTTP correlation decision=stopped");
        } else {
            self.http_result(run, log, wait, done)
        }
        true
    }
    fn cancelled(&self, t: &http::Ticket, run: &Run<'_>, log: &mut Log) {
        let done = t.cancel();
        self.observe(run, monitor::http_status(done), &[]);
        let stage = if done.started { "unknown" } else { "unsent" };
        self.event(
            log,
            "INFO",
            run,
            format_args!(
                "HTTP generation={} wait={} stage={stage} decision=invalidated",
                t.key.generation, t.key.wait
            ),
        );
    }
    pub(super) fn cancel_http(&mut self, id: usize, run: &Run<'_>, log: &mut Log) {
        if let Some(i) = self.pending_http.iter().position(|t| t.id() == id) {
            let t = self.pending_http.swap_remove(i);
            self.cancelled(&t, run, log);
        }
    }
    pub fn invalidate_http(&mut self, log: &mut Log) {
        for t in std::mem::take(&mut self.pending_http) {
            if let Some(run) = self.runs.get(&t.key.root) {
                self.cancelled(&t, run, log);
            }
        }
    }
}
