// Appended to the GENERATED program by tests.rs and built with `rustc --test`.
#[cfg(test)]
mod runtime_tests {
    use super::*;

    const T: u64 = 1_000_000;

    fn secs(value: u64) -> Time {
        Time { value, unit: TimeUnit::Seconds }
    }

    fn command(action: Action, loop_type: Option<Loop>, every: Option<u64>) -> Command {
        Command {
            timestamp: T,
            function: Function::Action(action),
            camera_id: "cam".to_string(),
            // Port 1: sends fail fast, which must not affect scheduling.
            camera_config: Config::new(".".to_string()).with_port(1),
            update_period: every.map(secs),
            loop_type,
            is_stop: false,
            record_id: Some(0),
        }
    }

    const SNAPSHOT: Action = Action::Static(StaticAction::Snapshot);
    const RECORD: Action = Action::Continuous(ContinuousAction::Record);

    /// (offset from T, is_stop, record_id) of everything left in the queue.
    fn step(c: Command, next_id: &mut u64) -> Vec<(u64, bool, Option<u64>)> {
        let mut queue = Vec::new();
        execute(c, &mut queue, next_id);
        queue.iter().map(|c| (c.timestamp - T, c.is_stop, c.record_id)).collect()
    }

    #[test]
    fn one_off_and_stop_commands_schedule_nothing() {
        let mut id = 1;
        assert!(step(command(SNAPSHOT, None, None), &mut id).is_empty());
        let mut stop = command(RECORD, Some(Loop::Continuous), None);
        stop.is_stop = true;
        assert!(step(stop, &mut id).is_empty());
        assert_eq!(id, 1);
    }

    #[test]
    fn continuous_stops_the_old_clip_before_starting_the_next() {
        let mut id = 1;
        let got = step(command(RECORD, Some(Loop::Continuous), None), &mut id);
        assert_eq!(got, [(300, true, Some(0)), (300, false, Some(1))]);
        assert_eq!(id, 2);
    }

    #[test]
    fn continuous_for_schedules_one_stop() {
        let l = Loop::ContinuousFor { action: ContinuousAction::Record, duration: secs(90) };
        assert_eq!(step(command(RECORD, Some(l), None), &mut 1), [(90, true, Some(0))]);
    }

    #[test]
    fn static_every_repeats() {
        let l = Loop::StaticEvery { action: StaticAction::Snapshot, every: secs(15) };
        assert_eq!(step(command(SNAPSHOT, Some(l), Some(15)), &mut 1), [(15, false, Some(0))]);
    }

    /// Runs a snapshot loop to completion and returns the offsets it fired at.
    fn firings(every: u64, duration: u64) -> Vec<u64> {
        let l = Loop::ActionEveryFor { action: SNAPSHOT, every: secs(every), duration: secs(duration) };
        let mut queue = vec![command(SNAPSHOT, Some(l), Some(every))];
        let mut fired = Vec::new();
        while !queue.is_empty() && fired.len() < 20 {
            let c = queue.remove(0);
            fired.push(c.timestamp - T);
            execute(c, &mut queue, &mut 1);
        }
        fired
    }

    #[test]
    fn static_every_for_ends_before_the_duration() {
        assert_eq!(firings(2, 5), [0, 2, 4]);
        assert_eq!(firings(5, 10), [0, 5]);
        assert_eq!(firings(10, 3), [0]);
    }

    /// Pins CURRENT behaviour: unlike the snapshot form, `duration` is the clip
    /// length and the loop never ends.
    #[test]
    fn record_every_for_repeats_forever() {
        let l = Loop::ActionEveryFor { action: RECORD, every: secs(60), duration: secs(10) };
        let mut id = 1;
        let got = step(command(RECORD, Some(l.clone()), Some(60)), &mut id);
        assert_eq!(got, [(10, true, Some(0)), (60, false, Some(1))]);

        let mut later = command(RECORD, Some(l), Some(60));
        later.timestamp = T + 86_400;
        assert_eq!(step(later, &mut id).len(), 2);
    }

    #[test]
    fn log_time_is_fixed_utc_minus_8() {
        assert_eq!(timestamp_to_time(8 * 3600), (0, 0, 0));
        assert_eq!(timestamp_to_time(86_400 + 8 * 3600 + 3_661), (1, 1, 1));
        assert_eq!(timestamp_to_time(86_400), (16, 0, 0));
    }
}
