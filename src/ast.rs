//! Abstract syntax tree for the Ssmile language grammar.
/// A complete Ssmile program.
const DEFAULT_PORT: u16 = 8080;
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Program {
    pub functions: Vec<Function>,
}

impl Program {
    pub fn new(functions: Vec<Function>) -> Self {
        Self { functions }
    }
}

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
    ScheduledAction {
        action: Action,
        at: At,
    },
    Sequence {
        first: Box<Function>,
        second: Box<Function>,
    },
    OnCamera(OnCamera),
}

/// `action`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    Static(StaticAction),
    Continuous(ContinuousAction),
}

/// `continuous`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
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

/// `on camera → camera function`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OnCamera {
    pub camera: Camera,
    pub function: Box<Function>,
}

/// `camera → camera identifier (config) {function}`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Camera {
    pub identifier: String,
    pub config: Config,
    pub function: Box<Function>,
}

impl Camera {
    pub fn new(identifier: impl Into<String>, config: Config, function: Function) -> Self {
        Self {
            identifier: identifier.into(),
            config,
            function: Box::new(function),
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
            name_format: "{year:04}-{month:02}-{day:02}-{timestamp}".to_string(),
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

/// `00 : 00 : 00` used by the `realtime` configuration.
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn record_every_ten_minutes_for_three_seconds_builds_expected_ast() {
        let ast = Function::Loop(Loop::ActionEveryFor {
            action: Action::Continuous(ContinuousAction::Record),
            every: Time::new(10, TimeUnit::Minutes),
            duration: Time::new(3, TimeUnit::Seconds),
        });

        let expected = Function::Loop(Loop::ActionEveryFor {
            action: Action::Continuous(ContinuousAction::Record),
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
}
