//! Abstract syntax tree for the Ssmile language grammar.
/// A complete Ssmile program containing one or more camera programs.
const DEFAULT_PORT: u16 = 9000;
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Program {
    pub cameras: Vec<Camera>,
}

impl Program {
    pub fn new(cameras: Vec<Camera>) -> Self {
        Self { cameras }
    }

    /// Parse a Ssmile program containing camera blocks.
    pub fn parse(source: &str) -> Result<Self, ParseError> {
        parse_program(source)
    }
}

/// A parse tree is the fully typed AST for a Ssmile program.
pub type ParseTree = Program;

/// `INT`: one or more decimal digits.
pub type Int = u64;

/// `time`: an integer followed by a unit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Time {
    pub value: Int,
    pub unit: TimeUnit,
}

impl Time {
    pub fn new(value: Int, unit: TimeUnit) -> Self {
        Self { value, unit }
    }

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
    Record(String),
    StopRecord(String),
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

///// `on camera → camera function`.
//#[derive(Debug, Clone, PartialEq, Eq)]
//pub struct OnCamera {
//    pub camera: Camera,
//    pub function: Box<Function>,
//}

/// `camera → camera identifier (config) {function}`.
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
        let timestamp = super::current_time();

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

    pub fn save_directory(&self) -> &str {
        &self.save_directory
    }
    pub fn name_format(&self) -> &str {
        &self.name_format
    }
    pub fn date(&self) -> &str {
        &self.date
    }
    pub fn time(&self) -> ClockTime {
        self.time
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

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseError {
    pub line: usize,
    pub message: String,
}

impl ParseError {
    fn new(line: usize, message: impl Into<String>) -> Self {
        Self {
            line,
            message: message.into(),
        }
    }
}

impl std::fmt::Display for ParseError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "line {}: {}", self.line, self.message)
    }
}

impl std::error::Error for ParseError {}

/// Parse a Ssmile program containing one or more `camera(config) { ... }` blocks.
pub fn parse_program(source: &str) -> Result<ParseTree, ParseError> {
    let mut lines = source.lines().enumerate();
    let mut cameras = Vec::new();

    while let Some((line_index, line)) = lines.next() {
        let header = line.trim();
        if header.is_empty() {
            continue;
        }

        let header_line = line_index + 1;
        let (identifier, config) = parse_camera_header(header, header_line)?;
        let mut body = String::new();
        let mut closed = false;

        for (_, body_line) in lines.by_ref() {
            if body_line.trim() == "}" {
                closed = true;
                break;
            }
            body.push_str(body_line);
            body.push('\n');
        }

        if !closed {
            return Err(ParseError::new(
                header_line,
                "expected '}' to close camera block",
            ));
        }

        let functions = parse_functions(&body).map_err(|mut error| {
            error.line += header_line;
            error
        })?;
        cameras.push(Camera::new(identifier, config, functions));
    }

    Ok(Program::new(cameras))
}

fn parse_camera_header(header: &str, line: usize) -> Result<(String, Config), ParseError> {
    let Some(open_paren) = header.find('(') else {
        return Err(ParseError::new(
            line,
            "expected camera declaration: <identifier>(<config>) {",
        ));
    };
    let Some(close_paren) = header[open_paren + 1..].find(')') else {
        return Err(ParseError::new(line, "expected ')' in camera declaration"));
    };
    let close_paren = open_paren + 1 + close_paren;

    let identifier = header[..open_paren].trim();
    let config_source = header[open_paren + 1..close_paren].trim();
    let block_start = header[close_paren + 1..].trim();

    if identifier.is_empty()
        || !identifier
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || character == '_')
    {
        return Err(ParseError::new(line, "invalid camera identifier"));
    }
    if block_start != "{" {
        return Err(ParseError::new(
            line,
            "expected '{' after camera declaration",
        ));
    }

    let config = parse_camera_config(config_source, line)?;
    Ok((identifier.to_string(), config))
}

fn parse_camera_config(source: &str, line: usize) -> Result<Config, ParseError> {
    let mut config = Config::default();
    if source.is_empty() {
        return Ok(config);
    }

    // Keep accepting legacy named config references, which currently use defaults.
    if !source.contains('=') {
        return Ok(config);
    }

    let mut seen = Vec::new();
    for field in source.split(',') {
        let Some((key, raw_value)) = field.split_once('=') else {
            return Err(ParseError::new(
                line,
                format!("expected a config assignment in '{field}'"),
            ));
        };
        let key = key.trim();
        let value = raw_value.trim();
        let value = value
            .strip_prefix('"')
            .and_then(|value| value.strip_suffix('"'))
            .unwrap_or(value);

        if key.is_empty() || value.is_empty() {
            return Err(ParseError::new(
                line,
                "config keys and values cannot be empty",
            ));
        }
        if seen.contains(&key) {
            return Err(ParseError::new(
                line,
                format!("duplicate config key '{key}'"),
            ));
        }
        seen.push(key);

        match key {
            "ip" => {
                value
                    .parse::<std::net::IpAddr>()
                    .map_err(|_| ParseError::new(line, format!("invalid IP address '{value}'")))?;
                config.ip = value.to_string();
            }
            "port" => {
                config.port = value
                    .parse::<u16>()
                    .map_err(|_| ParseError::new(line, format!("invalid port '{value}'")))?;
            }
            "savedir" => config.save_directory = value.to_string(),
            "nameformat" => config.name_format = value.to_string(),
            _ => {
                return Err(ParseError::new(line, format!("unknown config key '{key}'")));
            }
        }
    }

    Ok(config)
}

fn parse_functions(source: &str) -> Result<Vec<Function>, ParseError> {
    let mut functions = Vec::new();

    for (index, line) in split_instructions(source).into_iter().enumerate() {
        let line_number = index + 1;
        let instruction = line.trim();
        if instruction.is_empty() {
            continue;
        }

        functions.push(parse_function(instruction, line_number)?);
    }

    Ok(functions)
}

fn split_instructions(source: &str) -> Vec<String> {
    let mut instructions = Vec::new();

    for line in source.lines() {
        for instruction in line.split(';') {
            instructions.push(instruction.to_string());
        }
    }

    instructions
}

fn parse_function(instruction: &str, line: usize) -> Result<Function, ParseError> {
    let words = instruction
        .split_whitespace()
        .map(|word| word.trim_end_matches(|character: char| ",.".contains(character)))
        .collect::<Vec<_>>();

    if words.is_empty() {
        return Err(ParseError::new(line, "empty instruction"));
    }

    if words
        .first()
        .is_some_and(|word| word.eq_ignore_ascii_case("wait"))
    {
        if words.len() < 3 {
            return Err(ParseError::new(line, "expected: wait <integer> <unit>"));
        }
        let time = parse_time_words(&words[1..], line)?;
        return Ok(Function::Wait(time));
    }

    let action_end = ["at", "every", "for"]
        .iter()
        .filter_map(|word| find_word(&words, word))
        .min()
        .unwrap_or(words.len());
    if let Some(action) = parse_action_words(&words[..action_end]) {
        let at = find_word(&words, "at")
            .map(|at_index| parse_at_words(&words, at_index, line))
            .transpose()?;

        if let Some(every_index) = find_word(&words, "every") {
            let every_start = every_index + 1;
            let for_index = words
                .iter()
                .enumerate()
                .skip(every_start)
                .find_map(|(index, word)| word.eq_ignore_ascii_case("for").then_some(index));

            let every_end = [for_index, find_word(&words, "at")]
                .into_iter()
                .flatten()
                .min()
                .unwrap_or(words.len());
            if every_end < every_start + 2 {
                return Err(ParseError::new(
                    line,
                    "expected: <action> every <integer> <unit>",
                ));
            }

            let every = parse_time_words(&words[every_start..every_end], line)?;
            if let Some(for_index) = for_index {
                if for_index + 3 > words.len() {
                    return Err(ParseError::new(
                        line,
                        "expected: <action> every <integer> <unit> for <integer> <unit>",
                    ));
                }
                let duration = parse_time_words(&words[for_index + 1..], line)?;

                let loop_type = Loop::ActionEveryFor {
                    action,
                    every,
                    duration,
                };
                return Ok(match at {
                    Some(at) => Function::ScheduledLoop { loop_type, at },
                    None => Function::Loop(loop_type),
                });
            }

            if let Action::Static(static_action) = action {
                let loop_type = Loop::StaticEvery {
                    action: static_action,
                    every,
                };
                return Ok(match at {
                    Some(at) => Function::ScheduledLoop { loop_type, at },
                    None => Function::Loop(loop_type),
                });
            }

            return Err(ParseError::new(
                line,
                "a continuous action requires a duration: <action> every <integer> <unit> for <integer> <unit>",
            ));
        }

        if let Some(for_index) = find_word(&words, "for") {
            if let Action::Continuous(continuous_action) = action {
                let duration_end = find_word(&words, "at").unwrap_or(words.len());
                if for_index + 3 <= duration_end {
                    let duration = parse_time_words(&words[for_index + 1..duration_end], line)?;
                    let loop_type = Loop::ContinuousFor {
                        action: continuous_action,
                        duration,
                    };
                    return Ok(match at {
                        Some(at) => Function::ScheduledLoop { loop_type, at },
                        None => Function::Loop(loop_type),
                    });
                }
            }
            return Err(ParseError::new(
                line,
                "expected: <continuous action> for <integer> <unit>",
            ));
        }

        if let Some(at_index) = find_word(&words, "at") {
            if at_index + 3 > words.len() {
                return Err(ParseError::new(
                    line,
                    "expected: <action> at <integer> <unit>",
                ));
            }

            let time = parse_time_words(&words[at_index + 1..], line)?;
            let identifier = words[at_index + 3..].join(" ");

            return Ok(Function::ScheduledAction {
                action,
                at: At::new(time, identifier),
            });
        }

        return Ok(Function::Action(action));
    }

    Err(ParseError::new(
        line,
        format!("unknown instruction: {instruction}"),
    ))
}

fn parse_at_words(words: &[&str], at_index: usize, line: usize) -> Result<At, ParseError> {
    if at_index + 3 > words.len() {
        return Err(ParseError::new(
            line,
            "expected: at <integer> <unit> [identifier]",
        ));
    }

    let time = parse_time_words(&words[at_index + 1..], line)?;
    let identifier = words[at_index + 3..].join(" ");
    Ok(At::new(time, identifier))
}

fn find_word(words: &[&str], wanted: &str) -> Option<usize> {
    words
        .iter()
        .position(|word| word.eq_ignore_ascii_case(wanted))
}

fn parse_action_words(words: &[&str]) -> Option<Action> {
    let joined = words
        .iter()
        .map(|word| word.to_ascii_lowercase())
        .collect::<Vec<_>>()
        .join(" ");

    let compact = joined
        .chars()
        .filter(|character| !character.is_whitespace())
        .collect::<String>();
    if let Some(variable) = compact
        .strip_prefix("record(")
        .and_then(|value| value.strip_suffix(')'))
    {
        if !variable.is_empty() {
            return Some(Action::Continuous(ContinuousAction::Record(
                variable.to_string(),
            )));
        }
    }
    if let Some(variable) = compact
        .strip_prefix("stoprecord(")
        .and_then(|value| value.strip_suffix(')'))
    {
        if !variable.is_empty() {
            return Some(Action::Continuous(ContinuousAction::StopRecord(
                variable.to_string(),
            )));
        }
    }
    if joined == "snapshot" || joined.starts_with("snapshot ") {
        return Some(Action::Static(StaticAction::Snapshot));
    }
    if joined == "mic toggle"
        || joined.starts_with("mic toggle ")
        || joined == "toggle mic"
        || joined.starts_with("toggle mic ")
    {
        return Some(Action::Static(StaticAction::MicToggle));
    }
    if joined == "toggle timestamp" || joined.starts_with("toggle timestamp ") {
        return Some(Action::Static(StaticAction::ToggleTimestamp));
    }

    None
}

fn parse_time_words(words: &[&str], line: usize) -> Result<Time, ParseError> {
    if words.len() < 2 {
        return Err(ParseError::new(line, "expected: <integer> <unit>"));
    }

    let value = words[0].parse::<Int>().map_err(|_| {
        ParseError::new(
            line,
            format!("expected a decimal integer, found '{}'", words[0]),
        )
    })?;

    let unit = match words[1].to_ascii_lowercase().as_str() {
        "s" | "sec" | "secs" | "second" | "seconds" => TimeUnit::Seconds,
        "m" | "min" | "mins" | "minute" | "minutes" => TimeUnit::Minutes,
        "h" | "hr" | "hrs" | "hour" | "hours" => TimeUnit::Hours,
        unit => {
            return Err(ParseError::new(
                line,
                format!("unknown time unit '{unit}'; use seconds, minutes, or hours"),
            ));
        }
    };

    Ok(Time::new(value, unit))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse_camera_functions(source: &str) -> Vec<Function> {
        let source = format!("camera1(config1) {{\n{source}\n}}");
        parse_program(&source).unwrap().cameras.remove(0).functions
    }

    #[test]
    fn record_every_ten_minutes_for_three_seconds_builds_expected_ast() {
        let ast = Function::Loop(Loop::ActionEveryFor {
            action: Action::Continuous(ContinuousAction::Record("camera".to_string())),
            every: Time::new(10, TimeUnit::Minutes),
            duration: Time::new(3, TimeUnit::Seconds),
        });

        let expected = Function::Loop(Loop::ActionEveryFor {
            action: Action::Continuous(ContinuousAction::Record("camera".to_string())),
            every: Time {
                value: 10,
                unit: TimeUnit::Minutes,
            },
            duration: Time {
                value: 3,
                unit: TimeUnit::Seconds,
            },
        });

        assert_eq!(ast, expected);
    }

    #[test]
    fn parses_record_every_instruction() {
        let functions = parse_camera_functions("record(camera) every 5 seconds for 30 seconds");

        assert_eq!(
            functions,
            vec![Function::Loop(Loop::ActionEveryFor {
                action: Action::Continuous(ContinuousAction::Record("camera".to_string())),
                every: Time::new(5, TimeUnit::Seconds),
                duration: Time::new(30, TimeUnit::Seconds),
            })]
        );
    }

    #[test]
    fn parses_snapshot_at_instruction() {
        let functions = parse_camera_functions("snapshot at 10 seconds");

        assert_eq!(
            functions,
            vec![Function::ScheduledAction {
                action: Action::Static(StaticAction::Snapshot),
                at: At::new(Time::new(10, TimeUnit::Seconds), ""),
            }]
        );
    }

    #[test]
    fn parses_variable_record_actions() {
        let functions = parse_camera_functions("record(front) ; stop record(front)");

        assert_eq!(
            functions,
            vec![
                Function::Action(Action::Continuous(ContinuousAction::Record(
                    "front".to_string()
                ))),
                Function::Action(Action::Continuous(ContinuousAction::StopRecord(
                    "front".to_string()
                ))),
            ]
        );
    }

    #[test]
    fn parses_scheduled_loop() {
        let functions =
            parse_camera_functions("record(front) every 5 seconds for 30 seconds at 10 seconds");

        assert_eq!(
            functions,
            vec![Function::ScheduledLoop {
                loop_type: Loop::ActionEveryFor {
                    action: Action::Continuous(ContinuousAction::Record("front".to_string())),
                    every: Time::new(5, TimeUnit::Seconds),
                    duration: Time::new(30, TimeUnit::Seconds),
                },
                at: At::new(Time::new(10, TimeUnit::Seconds), ""),
            }]
        );
    }

    #[test]
    fn parses_multiple_instructions_and_wait() {
        let functions = parse_camera_functions(
            "record(camera) every 5 seconds for 30 seconds\nsnapshot at 10 seconds\nwait 2 minutes",
        );

        assert_eq!(functions.len(), 3);
        assert_eq!(
            functions[2],
            Function::Wait(Time::new(2, TimeUnit::Minutes))
        );
    }

    #[test]
    fn parses_multiple_camera_blocks() {
        let program = parse_program(
            "camera1(config1) {\n\
             record(front) every 50 seconds for 20 seconds\n\
             mic toggle\n\
             }\n\
             camera2(config2) {\n\
             snapshot\n\
             }",
        )
        .unwrap();

        assert_eq!(program.cameras.len(), 2);
        assert_eq!(program.cameras[0].identifier, "camera1");
        assert_eq!(program.cameras[0].functions.len(), 2);
        assert_eq!(
            program.cameras[0].functions[0],
            Function::Loop(Loop::ActionEveryFor {
                action: Action::Continuous(ContinuousAction::Record("front".to_string())),
                every: Time::new(50, TimeUnit::Seconds),
                duration: Time::new(20, TimeUnit::Seconds),
            })
        );
        assert_eq!(
            program.cameras[0].functions[1],
            Function::Action(Action::Static(StaticAction::MicToggle))
        );
        assert_eq!(program.cameras[1].identifier, "camera2");
        assert_eq!(
            program.cameras[1].functions,
            vec![Function::Action(Action::Static(StaticAction::Snapshot))]
        );
    }

    #[test]
    fn parses_inline_camera_config() {
        let program = parse_program(
            "camera1(ip = 127.0.0.0, port = 8080, savedir = ./save_clips/etc, nameformat = \"{id}-{timestamp}\") {\n}",
        )
        .unwrap();

        let config = &program.cameras[0].config;
        assert_eq!(config.ip(), "127.0.0.0");
        assert_eq!(config.port(), 8080);
        assert_eq!(config.save_directory, "./save_clips/etc");
        assert_eq!(config.name_format, "{id}-{timestamp}");
    }

    #[test]
    fn empty_camera_config_uses_defaults() {
        let program = parse_program("camera1() {\n}").unwrap();

        let config = &program.cameras[0].config;
        assert_eq!(config.ip(), "127.0.0.1");
        assert_eq!(config.port(), DEFAULT_PORT);
        assert_eq!(config.save_directory, ".");
    }

    #[test]
    fn unspecified_camera_config_fields_keep_their_defaults() {
        let program = parse_program("camera1(port = 9001) {\n}").unwrap();

        let config = &program.cameras[0].config;
        assert_eq!(config.ip(), "127.0.0.1");
        assert_eq!(config.port(), 9001);
        assert_eq!(config.save_directory, ".");
    }

    #[test]
    fn rejects_invalid_camera_config_values() {
        let error = parse_program("camera1(port = invalid) {\n}").unwrap_err();

        assert_eq!(error.line, 1);
        assert!(error.message.contains("invalid port"));
    }

    #[test]
    fn rejects_unclosed_camera_block() {
        let error = parse_program("camera1(config1) {\nsnapshot").unwrap_err();
        assert_eq!(error.line, 1);
        assert!(error.message.contains("close camera block"));
    }

    #[test]
    fn reports_body_parse_errors_at_the_source_line() {
        let error = parse_program("camera1(config1) {\nunknown action\n}").unwrap_err();
        assert_eq!(error.line, 2);
        assert!(error.message.contains("unknown instruction"));
    }

    #[test]
    fn rejects_unknown_time_unit() {
        let error = parse_program("camera1(config1) {\nsnapshot at 10 bananas\n}").unwrap_err();
        assert_eq!(error.line, 2);
        assert!(error.message.contains("unknown time unit"));
    }
}
