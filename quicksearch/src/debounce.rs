/// Trailing-edge scheduling for one background search at a time.
/// All times are monotonic milliseconds supplied by the caller.
#[derive(Debug, Default)]
pub struct SearchDebounce {
    generation: u64,
    deadline: Option<u64>,
    running: Option<u64>,
}

impl SearchDebounce {
    pub fn request(&mut self, now: u64, delay_ms: u32) {
        self.generation = self.generation.wrapping_add(1);
        self.deadline = Some(now.saturating_add(u64::from(delay_ms)));
    }

    pub fn cancel(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        self.deadline = None;
    }

    pub fn flush(&mut self, now: u64) {
        if self.deadline.is_some() {
            self.deadline = Some(now);
        }
    }

    pub fn poll(&mut self, now: u64) -> Option<u64> {
        if self.running.is_none() && self.deadline.is_some_and(|due| now >= due) {
            self.deadline = None;
            self.running = Some(self.generation);
            self.running
        } else {
            None
        }
    }

    pub fn complete(&mut self, generation: u64) -> bool {
        if self.running != Some(generation) {
            return false;
        }
        self.running = None;
        generation == self.generation
    }

    pub fn is_pending(&self) -> bool {
        self.deadline.is_some() || self.running == Some(self.generation)
    }

    pub fn has_deadline(&self) -> bool {
        self.deadline.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typing_five_characters_runs_only_after_last_pause() {
        let mut d = SearchDebounce::default();
        for now in [0, 40, 80, 120, 160] {
            d.request(now, 180);
            assert_eq!(d.poll(now), None);
        }
        assert_eq!(d.poll(339), None);
        let generation = d.poll(340).expect("one trailing-edge dispatch");
        assert_eq!(d.poll(500), None);
        assert!(d.complete(generation));
        assert!(!d.is_pending());
    }

    #[test]
    fn new_query_discards_old_result_and_coalesces_work() {
        let mut d = SearchDebounce::default();
        d.request(0, 180);
        let old = d.poll(180).unwrap();
        d.request(200, 180);
        d.request(250, 180);
        assert_eq!(d.poll(500), None);
        assert!(!d.complete(old));
        let new = d.poll(500).unwrap();
        assert_ne!(old, new);
        assert!(d.complete(new));
    }

    #[test]
    fn cancel_drops_pending_and_in_flight_result() {
        let mut d = SearchDebounce::default();
        d.request(0, 180);
        d.cancel();
        assert_eq!(d.poll(200), None);
        d.request(250, 180);
        let active = d.poll(430).unwrap();
        d.cancel();
        assert!(!d.complete(active));
        assert!(!d.is_pending());
    }

    #[test]
    fn flush_for_enter_dispatches_current_request_without_waiting() {
        let mut d = SearchDebounce::default();
        d.request(0, 180);
        d.flush(20);
        let generation = d.poll(20).unwrap();
        assert!(d.complete(generation));
    }
}
