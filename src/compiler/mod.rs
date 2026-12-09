use super::ast;
use std::cmp::Ordering;
use std::fs;
use std::path::PathBuf;

const PREFIX: &str = r#"use std::cmp::Ordering;
use std::env;
use std::io::Write;
use std::net::{TcpStream, ToSocketAddrs};
use std::process::exit;
use std::sync::OnceLock;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const DEFAULT_PORT: u16 = 9000;
const RECORDING_CLIP_SECONDS: u64 = 5 * 60;
static START_TIME: OnceLock<u64> = OnceLock::new();

// Return the current program running time in seconds
fn program_time() -> u64 {
    let start = START_TIME.get_or_init(current_time);

    current_time() - start
}

fn program_start_time() -> u64 {
    let start = START_TIME.get_or_init(current_time);
    *start
}

fn send_command(command: &Command) -> std::io::Result<()> {
    let ip = command.camera_config.ip();
    let port = command.camera_config.port();

    let mut message = format!(
        "timestamp={} | function={:?} | camera_id={} | camera_config={:?} | is_stop={}",
        command.timestamp,
        command.function,
        command.camera_id,
        command.camera_config,
        command.is_stop,
    );
    if let Some(id) = command.record_id {
        message.push_str(&format!(" | record_id={id}"));
    }
    message.push('\n'); // newline-terminated so the receiver can read line by line

    let address = (ip, port).to_socket_addrs()?.next().ok_or_else(|| {
        std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            format!("could not resolve {ip}:{port}"),
        )
    })?;

    let mut stream = TcpStream::connect_timeout(&address, Duration::from_secs(2))?;
    stream.write_all(message.as_bytes())?;
    stream.flush()
}

// Return the current unix time in seconds
fn current_time() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("Time went backwards")
        .as_secs()
}


pub type Int = u64;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Time {
    pub value: Int,
    pub unit: TimeUnit,
}

impl Time {
    pub fn to_seconds(&self) -> u64 {
        match self.unit {
            TimeUnit::Seconds => self.value,
            TimeUnit::Minutes => self.value * 60,
            TimeUnit::Hours => self.value * 3600,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TimeUnit {
    Seconds,
    Minutes,
    Hours,
}

/// `function`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Function {
    Wait(Time),
    Loop(Loop),
    Action(Action),
    ScheduledAction { action: Action, at: At },
    ScheduledLoop { loop_type: Loop, at: At },
}

/// `action`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    Static(StaticAction),
    Continuous(ContinuousAction),
}

/// `continuous`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ContinuousAction {
    Record,
}

/// `static`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StaticAction {
    Snapshot,
    MicToggle,
    ToggleTimestamp,
}

/// `loop`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Loop {
    StaticEvery {
        action: StaticAction,
        every: Time,
    },
    Continuous,
    ContinuousFor {
        action: ContinuousAction,
        duration: Time,
    },
    ActionEveryFor {
        action: Action,
        every: Time,
        duration: Time,
    },
}

/// `at`: a specific time and identifier.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct At {
    pub time: Time,
    pub identifier: String,
}

impl At {
    pub fn new(time: Time, identifier: impl Into<String>) -> Self {
        Self {
            time,
            identifier: identifier.into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Camera {
    pub identifier: String,
    pub config: Config,
    pub functions: Vec<Function>,
}

impl Camera {
    pub fn new(identifier: impl Into<String>, config: Config, functions: Vec<Function>) -> Self {
        Self {
            identifier: identifier.into(),
            config,
            functions,
        }
    }
}

/// `config`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    save_directory: String,
    name_format: String,
    date: String,
    time: ClockTime,
    ip: String,
    port: u16,
}

impl Default for Config {
    fn default() -> Self {
        let timestamp = current_time();

        // PST = UTC-8
        let pst_timestamp = timestamp - 8 * 3600;

        let days = pst_timestamp / 86400;
        let seconds = pst_timestamp % 86400;

        // Convert Unix days to calendar date
        let (year, month, day) = unix_days_to_date(days as i64);

        Self {
            save_directory: ".".to_string(),
            name_format: "{year:04}-{month:02}-{day:02}-{timestamp}-{id}".to_string(),
            date: format!("{year:04}-{month:02}-{day:02}"),
            time: ClockTime {
                hours: (seconds / 3600) as u32,
                minutes: ((seconds % 3600) / 60) as u32,
                seconds: (seconds % 60) as u32,
            },
            ip: "127.0.0.1".to_string(),
            port: DEFAULT_PORT,
        }
    }
}

impl Config {
    pub fn ip(&self) -> &str {
        &self.ip
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    /// Check if two `Config` instances are equal.
    pub fn equals(&self, other: &Self) -> bool {
        self.save_directory == other.save_directory
            && self.name_format == other.name_format
            && self.date == other.date
            && self.time == other.time
            && self.ip == other.ip
            && self.port == other.port
    }
}

// Convert days since 1970-01-01 to Gregorian calendar date.
fn unix_days_to_date(days: i64) -> (i64, u32, u32) {
    let z = days + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let mut year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = mp + if mp < 10 { 3 } else { -9 };

    year += if month <= 2 { 1 } else { 0 };

    (year, month as u32, day as u32)
}

pub fn timestamp_to_time(timestamp: u64) -> (u64, u64, u64) {
    let pst_timestamp = timestamp - 8 * 3600;
    let seconds = pst_timestamp % 86400;
    (seconds / 3600, (seconds % 3600) / 60, seconds % 60)
}

impl Config {
    pub fn new(save_directory: String) -> Self {
        Self {
            save_directory,
            ..Default::default()
        }
    }

    pub fn with_name_format(mut self, name_format: String) -> Self {
        if !name_format.is_empty() {
            self.name_format = name_format;
        }
        self
    }

    pub fn with_date(mut self, date: String) -> Self {
        if !date.is_empty() {
            self.date = date;
        }
        self
    }

    pub fn with_time(mut self, time: ClockTime) -> Self {
        self.time = time;
        self
    }

    pub fn with_ip(mut self, ip: String) -> Self {
        if !ip.is_empty() {
            self.ip = ip;
        }
        self
    }

    pub fn with_port(mut self, port: u16) -> Self {
        self.port = port;
        self
    }
}

/// `00 : 00 : 00` used by the time configuration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClockTime {
    pub hours: u32,
    pub minutes: u32,
    pub seconds: u32,
}

impl ClockTime {
    pub fn new(hours: u32, minutes: u32, seconds: u32) -> Option<Self> {
        if hours < 24 && minutes < 60 && seconds < 60 {
            Some(Self {
                hours,
                minutes,
                seconds,
            })
        } else {
            None
        }
    }
}

#[derive(Debug, Clone)]
struct Command {
    timestamp: u64,
    function: Function,
    camera_id: String,
    camera_config: Config,
    update_period: Option<Time>,
    loop_type: Option<Loop>,
    is_stop: bool,
    record_id: Option<u64>,
}

impl PartialEq for Command {
    fn eq(&self, other: &Self) -> bool {
        self.timestamp == other.timestamp
    }
}

impl Eq for Command {}

impl PartialOrd for Command {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Command {
    fn cmp(&self, other: &Self) -> Ordering {
        self.timestamp.cmp(&other.timestamp)
    }
}

fn execute(command: Command, commands: &mut Vec<Command>, recording_id: &mut u64) {
    fn insert_command(vec: &mut Vec<Command>, command: Command) {
        let pos = vec.partition_point(|c| c <= &command);
        vec.insert(pos, command);
    }

    let timestamp = current_time();

    if let Err(error) = send_command(&command) {
        eprintln!(
            "Error: could not send command to {}:{}: {error}",
            command.camera_config.ip(),
            command.camera_config.port()
        );
    }

    if command.is_stop {
        if matches!(
            command.function,
            Function::Action(Action::Continuous(ContinuousAction::Record))
        ) {
            let (hours, minutes, seconds) = timestamp_to_time(timestamp);
            println!(
                "{} stopped recording id: {} at {hours:02}:{minutes:02}:{seconds:02} timestamp: {timestamp}",
                command.camera_id,
                command.record_id.unwrap_or(0)
            );
        }
        return;
    }

    match &command.function {
        Function::Wait(_) => {}
        Function::Action(Action::Static(action)) => {
            let message = match action {
                StaticAction::Snapshot => "took snapshot",
                StaticAction::MicToggle => "toggled microphone",
                StaticAction::ToggleTimestamp => "toggled timestamp",
            };
            let (hours, minutes, seconds) = timestamp_to_time(timestamp);
            println!(
                "{} {message} at {hours:02}:{minutes:02}:{seconds:02} timestamp: {timestamp}",
                command.camera_id
            );
        }
        Function::Action(Action::Continuous(ContinuousAction::Record)) => {
            let (hours, minutes, seconds) = timestamp_to_time(timestamp);
            println!(
                "{} started recording id: {} at {hours:02}:{minutes:02}:{seconds:02} timestamp: {timestamp}",
                command.camera_id,
                command.record_id.unwrap_or(0)
            );
        }
        Function::Loop(_)
        | Function::ScheduledAction { .. }
        | Function::ScheduledLoop { .. } => {}
    }

    let update_period = command.update_period.as_ref().map(Time::to_seconds);

    match command.loop_type.clone() {
        Some(Loop::StaticEvery { .. }) => {
            if let Some(period) = update_period {
                let mut next_command = command;
                next_command.timestamp += period;
                insert_command(commands, next_command);
            }
        }
        Some(Loop::Continuous) => {
            let mut stop_command = command.clone();
            stop_command.timestamp += RECORDING_CLIP_SECONDS;
            stop_command.is_stop = true;
            insert_command(commands, stop_command);

            let mut next_command = command;
            next_command.timestamp += RECORDING_CLIP_SECONDS;
            next_command.record_id = Some(*recording_id);
            *recording_id += 1;
            insert_command(commands, next_command);
        }
        Some(Loop::ContinuousFor { action, duration }) => {
            let remaining = duration.to_seconds();
            let clip_duration = remaining.min(RECORDING_CLIP_SECONDS);

            let mut stop_command = command.clone();
            stop_command.timestamp += clip_duration;
            stop_command.is_stop = true;
            insert_command(commands, stop_command);

            if remaining > RECORDING_CLIP_SECONDS {
                let mut next_command = command;
                next_command.timestamp += RECORDING_CLIP_SECONDS;
                next_command.record_id = Some(*recording_id);
                *recording_id += 1;
                next_command.loop_type = Some(Loop::ContinuousFor {
                    action,
                    duration: Time {
                        value: remaining - RECORDING_CLIP_SECONDS,
                        unit: TimeUnit::Seconds,
                    },
                });
                insert_command(commands, next_command);
            }
        }
        Some(Loop::ActionEveryFor {
            action,
            duration,
            every,
        }) => match action {
            Action::Continuous(_) => {
                let remaining = duration.to_seconds();
                let clip_duration = remaining.min(RECORDING_CLIP_SECONDS);

                let mut stop_command = command.clone();
                stop_command.timestamp += clip_duration;
                stop_command.is_stop = true;
                insert_command(commands, stop_command);

                if remaining > RECORDING_CLIP_SECONDS {
                    let mut continuation = command.clone();
                    continuation.timestamp += RECORDING_CLIP_SECONDS;
                    continuation.record_id = Some(*recording_id);
                    *recording_id += 1;
                    continuation.loop_type = Some(Loop::ContinuousFor {
                        action: ContinuousAction::Record,
                        duration: Time {
                            value: remaining - RECORDING_CLIP_SECONDS,
                            unit: TimeUnit::Seconds,
                        },
                    });
                    continuation.update_period = None;
                    insert_command(commands, continuation);
                }

                if let Some(period) = update_period {
                    let mut next_command = command.clone();
                    next_command.timestamp += period;
                    next_command.record_id = Some(*recording_id);
                    *recording_id += 1;
                    insert_command(commands, next_command);
                }
            }
            Action::Static(_) => {
                if let Some(period) = update_period {
                    let next_duration = Time {
                        value: duration.to_seconds().saturating_sub(period),
                        unit: TimeUnit::Seconds,
                    };
                    if next_duration.value == 0 {
                        return;
                    }
                    let mut next_command = command.clone();
                    next_command.timestamp += period;
                    next_command.loop_type = Some(Loop::ActionEveryFor {
                        action,
                        duration: next_duration,
                        every,
                    });
                    insert_command(commands, next_command);
                }
            }
        },
        None => {}
    }
}

fn main() {
    let _ = program_start_time();
    let mut command_vector: Vec<Command> = vec![
"#;

const SUFFIX: &str = r#"
    while !command_vector.is_empty() {
        if current_time() >= command_vector[0].timestamp {
            let command = command_vector.remove(0);
            execute(command, &mut command_vector, &mut recording_id);
        } else {
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}
"#;

#[derive(Debug, Clone)]
struct Command {
    timestamp: u64,
    function: ast::Function,
    camera_id: String,
    camera_config: ast::Config,
    update_period: Option<ast::Time>,
    loop_type: Option<ast::Loop>,
    is_stop: bool,
    record_id: Option<u64>,
}

impl PartialEq for Command {
    fn eq(&self, other: &Self) -> bool {
        self.timestamp == other.timestamp
    }
}

impl Eq for Command {}

impl PartialOrd for Command {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Command {
    fn cmp(&self, other: &Self) -> Ordering {
        self.timestamp.cmp(&other.timestamp)
    }
}

fn insert_command(vec: &mut Vec<Command>, command: Command) {
    // 1. Empty: just push
    if vec.is_empty() {
        vec.push(command);
        return;
    }

    // 2. Binary search for the slot after the last duplicate, then insert
    let pos = vec.partition_point(|c| c <= &command);
    vec.insert(pos, command);
}

fn insert_commands(vec: &mut Vec<Command>, camera: ast::Camera, recording_id: &mut u64) {
    for f in &camera.functions {
        match f {
            ast::Function::Wait(time) => {
                let timestamp = super::current_time();
                let function = ast::Function::Wait(time.clone());
                let update_period = None;
                let loop_type = None;

                let command = Command {
                    timestamp,
                    function,
                    camera_id: camera.identifier.clone(),
                    camera_config: camera.config.clone(),
                    update_period,
                    loop_type,
                    is_stop: false,
                    record_id: None,
                };

                insert_command(vec, command);
            }
            ast::Function::Loop(l) => match l {
                ast::Loop::StaticEvery {
                    action: a,
                    every: e,
                } => {
                    let action = ast::Action::Static(*a);
                    let function = ast::Function::Action(action);
                    let timestamp = super::current_time();
                    let update_period = Some(e.clone());

                    let loop_type = Some(ast::Loop::StaticEvery {
                        action: *a,
                        every: e.clone(),
                    });

                    let command = Command {
                        timestamp,
                        function,
                        camera_id: camera.identifier.clone(),
                        camera_config: camera.config.clone(),
                        update_period,
                        loop_type,
                        is_stop: false,
                        record_id: None,
                    };
                    insert_command(vec, command);
                }

                ast::Loop::Continuous => {
                    let function = ast::Function::Action(ast::Action::Continuous(
                        ast::ContinuousAction::Record,
                    ));
                    let command = Command {
                        timestamp: super::current_time(),
                        function,
                        camera_id: camera.identifier.clone(),
                        camera_config: camera.config.clone(),
                        update_period: None,
                        loop_type: Some(ast::Loop::Continuous),
                        is_stop: false,
                        record_id: Some(*recording_id),
                    };
                    *recording_id += 1;
                    insert_command(vec, command);
                }
                ast::Loop::ContinuousFor {
                    action: a,
                    duration: d,
                } => {
                    let action = ast::Action::Continuous(a.clone());
                    let function = ast::Function::Action(action);
                    let timestamp = super::current_time();
                    let update_period = None;
                    let loop_type = Some(ast::Loop::ContinuousFor {
                        action: a.clone(),
                        duration: d.clone(),
                    });

                    let command = Command {
                        timestamp,
                        function,
                        camera_id: camera.identifier.clone(),
                        camera_config: camera.config.clone(),
                        update_period,
                        loop_type,
                        is_stop: false,
                        record_id: Some(*recording_id),
                    };

                    *recording_id += 1;
                    insert_command(vec, command);
                }
                ast::Loop::ActionEveryFor {
                    action: a,
                    every: e,
                    duration: d,
                } => {
                    let function = ast::Function::Action(a.clone());
                    let timestamp = super::current_time();
                    let update_period = Some(e.clone());
                    let loop_type = Some(ast::Loop::ActionEveryFor {
                        action: a.clone(),
                        duration: d.clone(),
                        every: e.clone(),
                    });

                    let command = Command {
                        timestamp,
                        function,
                        camera_id: camera.identifier.clone(),
                        camera_config: camera.config.clone(),
                        update_period,
                        loop_type,
                        record_id: Some(*recording_id),
                        is_stop: false,
                    };

                    *recording_id += 1;
                    insert_command(vec, command);
                }
            },

            ast::Function::Action(action) => {
                let timestamp = super::current_time();
                let function = ast::Function::Action(action.clone());
                let update_period = None;
                let loop_type = None;

                let command = Command {
                    timestamp,
                    function,
                    camera_id: camera.identifier.clone(),
                    camera_config: camera.config.clone(),
                    update_period,
                    loop_type,
                    is_stop: false,
                    record_id: Some(*recording_id),
                };
                *recording_id += 1;
                insert_command(vec, command);
            }
            ast::Function::ScheduledAction { action, at } => {
                let timestamp = super::program_start_time() + at.time.to_seconds();
                let function = ast::Function::Action(action.clone());
                let update_period = None;
                let loop_type = None;

                let command = Command {
                    timestamp,
                    function,
                    camera_id: camera.identifier.clone(),
                    camera_config: camera.config.clone(),
                    update_period,
                    loop_type,
                    is_stop: false,
                    record_id: Some(*recording_id),
                };
                *recording_id += 1;
                insert_command(vec, command);
            }
            ast::Function::ScheduledLoop { loop_type, at } => {
                let timestamp = super::program_start_time() + at.time.to_seconds();

                let (function, update_period) = match loop_type.clone() {
                    ast::Loop::StaticEvery {
                        action: a,
                        every: e,
                    } => (ast::Function::Action(ast::Action::Static(a)), Some(e)),
                    ast::Loop::Continuous => (
                        ast::Function::Action(ast::Action::Continuous(
                            ast::ContinuousAction::Record,
                        )),
                        None,
                    ),
                    ast::Loop::ContinuousFor {
                        action: a,
                        duration: _,
                    } => (ast::Function::Action(ast::Action::Continuous(a)), None),
                    ast::Loop::ActionEveryFor {
                        action: a,
                        every: e,
                        duration: _,
                    } => (ast::Function::Action(a.clone()), Some(e)),
                };

                let loop_type = Some(loop_type.clone());

                let command = Command {
                    timestamp,
                    function,
                    camera_id: camera.identifier.clone(),
                    camera_config: camera.config.clone(),
                    update_period,
                    loop_type,
                    is_stop: false,
                    record_id: Some(*recording_id),
                };
                insert_command(vec, command);
                *recording_id += 1;
            }
        }
    }
}

fn program_to_vector(program: &ast::Program) -> (Vec<Command>, u64) {
    let mut vec: Vec<Command> = Vec::new();
    let mut current_recording_id: u64 = 0;
    for camera in &program.cameras {
        insert_commands(&mut vec, camera.clone(), &mut current_recording_id);
    }
    (vec, current_recording_id)
}

fn compile(vec: Vec<Command>, recording_id: u64) -> String {
    // ---- helpers that render AST values as Rust expressions for the generated program ----

    fn lit(s: &str) -> String {
        // `{:?}` on a str yields a valid, properly escaped Rust string literal.
        format!("{:?}.to_string()", s)
    }

    fn gen_unit(unit: ast::TimeUnit) -> &'static str {
        match unit {
            ast::TimeUnit::Seconds => "TimeUnit::Seconds",
            ast::TimeUnit::Minutes => "TimeUnit::Minutes",
            ast::TimeUnit::Hours => "TimeUnit::Hours",
        }
    }

    fn gen_time(time: &ast::Time) -> String {
        format!(
            "Time {{ value: {}, unit: {} }}",
            time.value,
            gen_unit(time.unit)
        )
    }

    fn gen_static(action: ast::StaticAction) -> &'static str {
        match action {
            ast::StaticAction::Snapshot => "StaticAction::Snapshot",
            ast::StaticAction::MicToggle => "StaticAction::MicToggle",
            ast::StaticAction::ToggleTimestamp => "StaticAction::ToggleTimestamp",
        }
    }

    fn gen_continuous(action: &ast::ContinuousAction) -> String {
        match action {
            ast::ContinuousAction::Record => "ContinuousAction::Record".to_string(),
        }
    }

    fn gen_action(action: &ast::Action) -> String {
        match action {
            ast::Action::Static(a) => format!("Action::Static({})", gen_static(*a)),
            ast::Action::Continuous(a) => format!("Action::Continuous({})", gen_continuous(a)),
        }
    }

    fn gen_loop(l: &ast::Loop) -> String {
        match l {
            ast::Loop::StaticEvery { action, every } => format!(
                "Loop::StaticEvery {{ action: {}, every: {} }}",
                gen_static(*action),
                gen_time(every)
            ),
            ast::Loop::Continuous => "Loop::Continuous".to_string(),
            ast::Loop::ContinuousFor { action, duration } => format!(
                "Loop::ContinuousFor {{ action: {}, duration: {} }}",
                gen_continuous(action),
                gen_time(duration)
            ),
            ast::Loop::ActionEveryFor {
                action,
                every,
                duration,
            } => format!(
                "Loop::ActionEveryFor {{ action: {}, every: {}, duration: {} }}",
                gen_action(action),
                gen_time(every),
                gen_time(duration)
            ),
        }
    }

    fn gen_at(at: &ast::At) -> String {
        format!(
            "At {{ time: {}, identifier: {} }}",
            gen_time(&at.time),
            lit(&at.identifier)
        )
    }

    fn gen_function(function: &ast::Function) -> String {
        match function {
            ast::Function::Wait(t) => format!("Function::Wait({})", gen_time(t)),
            ast::Function::Loop(l) => format!("Function::Loop({})", gen_loop(l)),
            ast::Function::Action(a) => format!("Function::Action({})", gen_action(a)),
            ast::Function::ScheduledAction { action, at } => format!(
                "Function::ScheduledAction {{ action: {}, at: {} }}",
                gen_action(action),
                gen_at(at)
            ),
            ast::Function::ScheduledLoop { loop_type, at } => format!(
                "Function::ScheduledLoop {{ loop_type: {}, at: {} }}",
                gen_loop(loop_type),
                gen_at(at)
            ),
        }
    }

    fn gen_config(config: &ast::Config) -> String {
        let t = config.time();
        format!(
            "Config {{ save_directory: {}, name_format: {}, date: {}, \
         time: ClockTime {{ hours: {}, minutes: {}, seconds: {} }}, ip: {}, port: {} }}",
            lit(config.save_directory()),
            lit(config.name_format()),
            lit(config.date()),
            t.hours,
            t.minutes,
            t.seconds,
            lit(config.ip()),
            config.port()
        )
    }

    // ---- build the vector body ----

    // The vector is already sorted by timestamp. Timestamps were computed against the
    // compiler's clock, so emit them as offsets from the earliest command, anchored to the
    // generated program's own start time.
    let base = vec.first().map(|c| c.timestamp).unwrap_or(0);

    let mut compiled_string = String::new();

    for command in &vec {
        let offset = command.timestamp.saturating_sub(base);

        let update_period = match &command.update_period {
            Some(t) => format!("Some({})", gen_time(t)),
            None => "None".to_string(),
        };
        let loop_type = match &command.loop_type {
            Some(l) => format!("Some({})", gen_loop(l)),
            None => "None".to_string(),
        };
        let record_id = match command.record_id {
            Some(id) => format!("Some({id})"),
            None => "None".to_string(),
        };

        compiled_string.push_str(&format!(
            "        Command {{\n\
             \x20           timestamp: program_start_time() + {},\n\
             \x20           function: {},\n\
             \x20           camera_id: {},\n\
             \x20           camera_config: {},\n\
             \x20           update_period: {},\n\
             \x20           loop_type: {},\n\
             \x20           is_stop: {},\n\
             \x20           record_id: {},\n\
             \x20       }},\n",
            offset,
            gen_function(&command.function),
            lit(&command.camera_id),
            gen_config(&command.camera_config),
            update_period,
            loop_type,
            command.is_stop,
            record_id,
        ));
    }

    // Close the `vec![` opened at the end of PREFIX, then declare the recording counter.
    compiled_string.push_str("    ];\n");
    compiled_string.push_str(&format!(
        "    let mut recording_id: u64 = {};\n",
        recording_id
    ));

    compiled_string
}

pub fn run_compiler(args: Vec<String>) -> i32 {
    let Some(input_path) = args.get(2) else {
        eprintln!("Error: missing source file");
        return 1;
    };

    let source = match fs::read_to_string(input_path) {
        Ok(source) => source,
        Err(error) => {
            eprintln!("Error: could not read '{input_path}': {error}");
            return 1;
        }
    };

    let program = match ast::parse_program(&source) {
        Ok(program) => program,
        Err(error) => {
            eprintln!("Error: could not parse '{input_path}': {error}");
            return 1;
        }
    };

    let (timed_vector, last_id) = program_to_vector(&program);

    let compiled_string: String = format!("{}{}{}", PREFIX, compile(timed_vector, last_id), SUFFIX);

    let mut output_path = PathBuf::from(input_path);
    output_path.set_extension("rs");

    let output = compiled_string;

    if let Err(error) = fs::write(&output_path, format!("{output}\n")) {
        eprintln!(
            "Error: could not write '{}': {error}",
            output_path.display()
        );
        return 1;
    }

    println!("Wrote rust code to {}", output_path.display());

    0
}
