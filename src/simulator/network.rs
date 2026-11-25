//! Camera command simulator (std only, no `main`).
//!
//! Receives the one-line text commands sent by the interpreter's `send_command` and
//! reacts to each one by printing a status line. It does nothing until a command arrives.
//!
//! Wire format (one command per line, produced by `send_command`):
//!
//! ```text
//! timestamp=<u64 seconds> | function=<Debug of ast::Function> | camera_id=<str> |
//! camera_config=<Debug of ast::Config> | is_stop=<bool> [| record_id=<u64>]
//! ```
//!
//! Public API (call these from `mod.rs`):
//!
//! * [`bind`]  - create the listener for an ip string and port
//! * [`serve`] - run the simulator on the calling thread (blocks forever)
//!
//! # Save paths
//!
//! Recordings and screenshots report `save_directory/<name_format>.mp4` and `.png`.
//! `name_format` comes from the camera config. Inside it `{year}`, `{month}`, `{day}`,
//! `{timestamp}` and `{id}` are replaced, with an optional zero-pad width such as
//! `{year:04}`. Everything outside `{}` is literal, and unknown `{names}` are left as-is.
//! Year/month/day are derived from the command's timestamp (seconds) in PST (UTC-8), the
//! same fixed offset `ast.rs` uses.
//!
//! # Adding a new command
//!
//! 1. Add a variant to [`Action`].
//! 2. Add one line to [`Action::parse`] that recognises its `function=` text.
//! 3. Add one arm to [`State::apply`]. Return `Some(text)` to print a line, `None` to stay
//!    silent. New simulated state (like `mic_on`) goes in [`State`].
#![allow(dead_code)]

use std::collections::HashMap;
use std::io::{self, BufRead, BufReader};
use std::net::{TcpListener, TcpStream};
use std::time::Duration;

/// Used when no port is given.
pub const DEFAULT_PORT: u16 = 8080;
/// A client that connects but sends nothing is dropped after this long.
const READ_TIMEOUT: Duration = Duration::from_secs(5);
/// Used when the config line has no readable `name_format`. Matches `ast::Config::default`.
const DEFAULT_NAME_FORMAT: &str = "{year:04}-{month:02}-{day:02}-{timestamp}";
/// Fixed local offset used to derive the calendar date (PST), as in `ast.rs`.
const PST_OFFSET_SECS: i64 = -8 * 3600;

// ---------------------------------------------------------------------------------
// Public API
// ---------------------------------------------------------------------------------

/// Bind a listener on `addr` (an ip as a string; empty means all interfaces) and `port`.
/// `port` may be a `u16` or an `Option<u16>`; `None` uses [`DEFAULT_PORT`].
pub fn bind(addr: &str, port: impl Into<Option<u16>>) -> io::Result<TcpListener> {
    let addr = addr.trim();
    let addr = if addr.is_empty() { "0.0.0.0" } else { addr };
    TcpListener::bind((addr, port.into().unwrap_or(DEFAULT_PORT)))
}

/// Run the simulator on the calling thread. Blocks waiting for commands.
///
/// Connections are handled one at a time, in arrival order, so commands are applied in the
/// order the interpreter sent them (the sender connects, writes and closes for each one).
pub fn serve(listener: TcpListener) -> io::Result<()> {
    eprintln!("camera simulator listening on {}", listener.local_addr()?);
    let mut state = State::default();
    for conn in listener.incoming() {
        match conn {
            Ok(stream) => handle_connection(stream, &mut state),
            Err(e) => eprintln!("accept error: {e}"),
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------------
// Simulated camera
// ---------------------------------------------------------------------------------

/// Everything the simulated camera remembers between commands.
#[derive(Debug, Default)]
struct State {
    mic_on: bool,
    timestamp_on: bool,
    /// Start timestamp of each running recording, by id. The video file is named when the
    /// recording starts, so the stop report uses this to print the same file name.
    recordings: HashMap<u64, u64>,
}

/// The commands the simulator understands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Action {
    Wait,
    Snapshot,
    MicToggle,
    ToggleTimestamp,
    Record,
    StopRecord,
}

impl Action {
    /// Recognise the `function=` text (the `Debug` output of `ast::Function`).
    fn parse(function: &str) -> Option<Self> {
        let f = function.trim();
        match f {
            "Action(Static(Snapshot))" => Some(Self::Snapshot),
            "Action(Static(MicToggle))" => Some(Self::MicToggle),
            "Action(Static(ToggleTimestamp))" => Some(Self::ToggleTimestamp),
            _ if f.starts_with("Action(Continuous(Record(") => Some(Self::Record),
            _ if f.starts_with("Action(Continuous(StopRecord(") => Some(Self::StopRecord),
            _ if f.starts_with("Wait(") => Some(Self::Wait),
            _ => None,
        }
    }
}

impl State {
    /// Apply one command. Returns the line to print, if the command produces one.
    fn apply(&mut self, msg: &Message) -> Option<String> {
        match msg.action {
            Action::Wait => None,
            Action::MicToggle => {
                self.mic_on = !self.mic_on;
                Some(format!("mic toggled {}", on_off(self.mic_on)))
            }
            Action::ToggleTimestamp => {
                self.timestamp_on = !self.timestamp_on;
                Some(format!("timestamp toggled {}", on_off(self.timestamp_on)))
            }
            Action::Snapshot => Some(format!(
                "screenshot{} saving to {}",
                self.at_time(msg),
                save_path(msg, msg.timestamp, "png")
            )),
            // The interpreter marks the end of a timed recording as a Record with is_stop.
            Action::Record if msg.is_stop => Some(self.stopped(msg)),
            Action::StopRecord => Some(self.stopped(msg)),
            Action::Record => {
                if let Some(id) = msg.record_id {
                    self.recordings.insert(id, msg.timestamp);
                }
                Some(format!(
                    "started recording id: {}{}{}",
                    id_text(msg),
                    if self.mic_on { " with audio" } else { "" },
                    self.at_time(msg)
                ))
            }
        }
    }

    fn stopped(&mut self, msg: &Message) -> String {
        let start = msg
            .record_id
            .and_then(|id| self.recordings.remove(&id))
            .unwrap_or(msg.timestamp);
        format!(
            "stopped recording id: {}{}{} saving to {}",
            id_text(msg),
            if self.mic_on { " with mic" } else { "" },
            self.at_time(msg),
            save_path(msg, start, "mp4")
        )
    }

    /// " at time: <timestamp>" when timestamps are enabled, otherwise nothing.
    fn at_time(&self, msg: &Message) -> String {
        if self.timestamp_on {
            format!(" at time: {}", msg.timestamp)
        } else {
            String::new()
        }
    }
}

fn on_off(on: bool) -> &'static str {
    if on { "on" } else { "off" }
}

fn id_text(msg: &Message) -> String {
    msg.record_id
        .map_or_else(|| "unknown".to_string(), |id| id.to_string())
}

// ---------------------------------------------------------------------------------
// Save paths
// ---------------------------------------------------------------------------------

/// `save_directory/<name_format expanded>.<ext>`; `timestamp` (seconds) fills the
/// `{year}`, `{month}`, `{day}` and `{timestamp}` parameters.
fn save_path(msg: &Message, timestamp: u64, ext: &str) -> String {
    let name = expand_name(&msg.name_format, timestamp, msg.record_id);
    format!("{}/{name}.{ext}", msg.save_dir.trim_end_matches('/'))
}

/// Replace `{year}`, `{month}`, `{day}`, `{timestamp}` and `{id}` in `format`.
/// An optional `:NN` suffix zero-pads to width NN (e.g. `{month:02}`). Text outside `{}`
/// is literal; unknown names (and `{id}` when there is no id) are left untouched.
fn expand_name(format: &str, timestamp: u64, id: Option<u64>) -> String {
    let (year, month, day) = civil_date(timestamp);
    let mut out = String::new();
    let mut rest = format;
    while let Some(open) = rest.find('{') {
        out.push_str(&rest[..open]);
        let after = &rest[open + 1..];
        let Some(close) = after.find('}') else {
            out.push_str(&rest[open..]); // unclosed brace: keep the remainder literally
            return out;
        };
        let token = &after[..close];
        let (name, spec) = token.split_once(':').unwrap_or((token, ""));
        let value = match name.trim() {
            "year" => Some(year.to_string()),
            "month" => Some(month.to_string()),
            "day" => Some(day.to_string()),
            "timestamp" => Some(timestamp.to_string()),
            "id" => id.map(|i| i.to_string()),
            _ => None,
        };
        match value {
            Some(v) => out.push_str(&zero_pad(&v, spec)),
            None => {
                out.push('{');
                out.push_str(token);
                out.push('}');
            }
        }
        rest = &after[close + 1..];
    }
    out.push_str(rest);
    out
}

/// Apply a width spec like "04" or "2" (zero-padded, never truncated).
fn zero_pad(value: &str, spec: &str) -> String {
    let width = spec
        .trim()
        .trim_start_matches('0')
        .parse::<usize>()
        .unwrap_or(0);
    format!("{value:0>width$}")
}

/// (year, month, day) for a Unix timestamp in seconds, at the fixed PST offset.
fn civil_date(timestamp: u64) -> (i64, u32, u32) {
    let local = timestamp as i64 + PST_OFFSET_SECS;
    let days = local.div_euclid(86_400);

    // Days since 1970-01-01 -> civil date (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = (if mp < 10 { mp + 3 } else { mp - 9 }) as u32;
    let year = yoe + era * 400 + if month <= 2 { 1 } else { 0 };
    (year, month, day)
}

// ---------------------------------------------------------------------------------
// Wire parsing
// ---------------------------------------------------------------------------------

/// One decoded command line.
#[derive(Debug)]
struct Message {
    timestamp: u64,
    action: Action,
    camera_id: String,
    save_dir: String,
    name_format: String,
    is_stop: bool,
    record_id: Option<u64>,
}

impl Message {
    fn parse(line: &str) -> Result<Self, String> {
        let mut timestamp = None;
        let mut function = None;
        let mut camera_id = None;
        let mut config = None;
        let mut is_stop = None;
        let mut record_id = None;

        for field in line.split(" | ") {
            let Some((key, value)) = field.split_once('=') else {
                continue;
            };
            match key.trim() {
                "timestamp" => timestamp = value.trim().parse::<u64>().ok(),
                "function" => function = Some(value.trim()),
                "camera_id" => camera_id = Some(value.to_string()),
                "camera_config" => config = Some(value),
                "is_stop" => is_stop = value.trim().parse::<bool>().ok(),
                "record_id" => record_id = value.trim().parse::<u64>().ok(),
                _ => {}
            }
        }

        let function = function.ok_or("missing function")?;
        Ok(Self {
            timestamp: timestamp.ok_or("missing or invalid timestamp")?,
            action: Action::parse(function)
                .ok_or_else(|| format!("unknown function '{function}'"))?,
            camera_id: camera_id.unwrap_or_default(),
            save_dir: config
                .and_then(|c| debug_string_field(c, "save_directory"))
                .unwrap_or_else(|| ".".to_string()),
            name_format: config
                .and_then(|c| debug_string_field(c, "name_format"))
                .unwrap_or_else(|| DEFAULT_NAME_FORMAT.to_string()),
            is_stop: is_stop.unwrap_or(false),
            record_id,
        })
    }
}

/// Pull a `String` field out of a struct's `Debug` text, e.g. `save_directory: "out"`.
fn debug_string_field(debug: &str, field: &str) -> Option<String> {
    let marker = format!("{field}: \"");
    let rest = &debug[debug.find(&marker)? + marker.len()..];
    let mut out = String::new();
    let mut chars = rest.chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => return Some(out),
            '\\' => match chars.next()? {
                'n' => out.push('\n'),
                't' => out.push('\t'),
                'r' => out.push('\r'),
                other => out.push(other),
            },
            c => out.push(c),
        }
    }
    None
}

// ---------------------------------------------------------------------------------
// Connection handling
// ---------------------------------------------------------------------------------

fn handle_connection(stream: TcpStream, state: &mut State) {
    let _ = stream.set_read_timeout(Some(READ_TIMEOUT));
    for line in BufReader::new(stream).lines() {
        let Ok(line) = line else { break };
        if line.trim().is_empty() {
            continue;
        }
        match Message::parse(&line) {
            Ok(msg) => {
                if let Some(output) = state.apply(&msg) {
                    println!("{output}");
                }
            }
            Err(e) => eprintln!("ignored bad command ({e}): {line}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 2026-11-25 02:18:00 UTC, which is 2026-11-24 18:18 in PST.
    const TS: u64 = 1_795_573_080;
    const DEFAULT_FORMAT: &str = "{year:04}-{month:02}-{day:02}-{timestamp}";

    const RECORD: &str = r#"Action(Continuous(Record("front")))"#;
    const STOP_RECORD: &str = r#"Action(Continuous(StopRecord("front")))"#;
    const SNAPSHOT: &str = "Action(Static(Snapshot))";
    const MIC: &str = "Action(Static(MicToggle))";
    const TIMESTAMP: &str = "Action(Static(ToggleTimestamp))";

    fn line(
        function: &str,
        timestamp: u64,
        is_stop: bool,
        record_id: Option<u64>,
        name_format: &str,
    ) -> String {
        let mut l = format!(
            "timestamp={timestamp} | function={function} | camera_id=prog.ssmile | \
             camera_config=Config {{ save_directory: \"out\", name_format: \"{name_format}\", \
             date: \"d\", time: ClockTime {{ hours: 1, minutes: 2, seconds: 3 }}, \
             ip: \"127.0.0.1\", port: 8080 }} | is_stop={is_stop}"
        );
        if let Some(id) = record_id {
            l.push_str(&format!(" | record_id={id}"));
        }
        l
    }

    fn send_at(
        state: &mut State,
        function: &str,
        timestamp: u64,
        is_stop: bool,
        id: Option<u64>,
    ) -> Option<String> {
        let l = line(function, timestamp, is_stop, id, DEFAULT_FORMAT);
        state.apply(&Message::parse(&l).unwrap())
    }

    fn send(state: &mut State, function: &str, is_stop: bool, id: Option<u64>) -> Option<String> {
        send_at(state, function, TS, is_stop, id)
    }

    #[test]
    fn record_and_stop_with_everything_off() {
        let mut s = State::default();
        assert_eq!(
            send(&mut s, RECORD, false, Some(3)).unwrap(),
            "started recording id: 3"
        );
        assert_eq!(
            send(&mut s, RECORD, true, Some(3)).unwrap(),
            format!("stopped recording id: 3 saving to out/2026-11-24-{TS}.mp4")
        );
    }

    #[test]
    fn toggles_are_reported_and_change_the_output() {
        let mut s = State::default();
        assert_eq!(
            send(&mut s, TIMESTAMP, false, None).unwrap(),
            "timestamp toggled on"
        );
        assert_eq!(
            send(&mut s, RECORD, false, Some(3)).unwrap(),
            format!("started recording id: 3 at time: {TS}")
        );
        assert_eq!(send(&mut s, MIC, false, None).unwrap(), "mic toggled on");
        assert_eq!(
            send(&mut s, RECORD, false, Some(4)).unwrap(),
            format!("started recording id: 4 with audio at time: {TS}")
        );
        assert_eq!(
            send(&mut s, STOP_RECORD, false, Some(4)).unwrap(),
            format!(
                "stopped recording id: 4 with mic at time: {TS} saving to out/2026-11-24-{TS}.mp4"
            )
        );
        assert_eq!(send(&mut s, MIC, false, None).unwrap(), "mic toggled off");
        assert_eq!(
            send(&mut s, TIMESTAMP, false, None).unwrap(),
            "timestamp toggled off"
        );
    }

    #[test]
    fn stop_uses_the_start_time_for_the_file_name() {
        let mut s = State::default();
        send_at(&mut s, RECORD, TS, false, Some(9));
        let out = send_at(&mut s, RECORD, TS + 30, true, Some(9)).unwrap();
        assert_eq!(
            out,
            format!("stopped recording id: 9 saving to out/2026-11-24-{TS}.mp4")
        );
    }

    #[test]
    fn snapshot_output() {
        let mut s = State::default();
        assert_eq!(
            send(&mut s, SNAPSHOT, false, None).unwrap(),
            format!("screenshot saving to out/2026-11-24-{TS}.png")
        );
        send(&mut s, TIMESTAMP, false, None);
        assert_eq!(
            send(&mut s, SNAPSHOT, false, None).unwrap(),
            format!("screenshot at time: {TS} saving to out/2026-11-24-{TS}.png")
        );
    }

    #[test]
    fn custom_name_format_with_id_and_literals() {
        let mut s = State::default();
        let l = line(
            SNAPSHOT,
            TS,
            false,
            Some(7),
            "clip_{id}_{day}.{month:03}_{nope}_x",
        );
        let out = s.apply(&Message::parse(&l).unwrap()).unwrap();
        assert_eq!(out, "screenshot saving to out/clip_7_24.011_{nope}_x.png");
    }

    #[test]
    fn expand_name_edge_cases() {
        // 2026-03-01 00:00 PST and the second before it (still Feb 28 in PST).
        assert_eq!(
            expand_name("{year}-{month:02}-{day:02}", 1_772_352_000, None),
            "2026-03-01"
        );
        assert_eq!(
            expand_name("{year}-{month:02}-{day:02}", 1_772_351_999, None),
            "2026-02-28"
        );
        assert_eq!(expand_name("{id}", TS, None), "{id}"); // no id: left as-is
        assert_eq!(expand_name("a{year", TS, None), "a{year"); // unclosed brace
        assert_eq!(expand_name("plain", TS, None), "plain");
    }

    #[test]
    fn wait_is_silent_and_garbage_is_rejected() {
        let mut s = State::default();
        assert_eq!(
            send(
                &mut s,
                "Wait(Time { value: 2, unit: Minutes })",
                false,
                None
            ),
            None
        );
        assert!(Message::parse("hello").is_err());
        assert!(Message::parse(&line("Bogus", TS, false, None, DEFAULT_FORMAT)).is_err());
    }
}
