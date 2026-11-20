//! Abstract syntax tree for the Ssmile language grammar.

/// A complete Ssmile program.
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
    Config(Config),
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
pub enum Config {
    Save { directory: String },
    Format { name_format: String },
    Date { date: String },
    Realtime { time: ClockTime },
    IP { ip: String },
    Port { ip: String },
}

/// `00 : 00 : 00` used by the `realtime` configuration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClockTime {
    pub hours: u8,
    pub minutes: u8,
    pub seconds: u8,
}

impl ClockTime {
    pub fn new(hours: u8, minutes: u8, seconds: u8) -> Option<Self> {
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
