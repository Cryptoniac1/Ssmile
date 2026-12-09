use super::ast;
use std::cmp::Ordering;
use std::fs;
use std::io::Write;
use std::net::{TcpStream, ToSocketAddrs};
use std::path::PathBuf;
use std::time::Duration;

const RECORDING_CLIP_SECONDS: u64 = 5 * 60;

pub fn run_interpreter(args: Vec<String>) -> i32 {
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

    let mut interpreter = SsmileInterpreter::new();
    interpreter.insert_commands(program.cameras);
    interpreter.interpret();

    let mut output_path = PathBuf::from(input_path);
    output_path.set_extension("out.txt");
    let output = interpreter.output().join("\n");
    if let Err(error) = fs::write(&output_path, format!("{output}\n")) {
        eprintln!(
            "Error: could not write '{}': {error}",
            output_path.display()
        );
        return 1;
    }

    println!("Wrote interpreter output to {}", output_path.display());
    0
}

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

pub struct SsmileInterpreter {
    //vars: HashSet<String>,
    current_commands: Vec<Command>,
    recording_id: u64,
    output_buffer: Vec<String>,
}

impl SsmileInterpreter {
    pub fn new() -> Self {
        Self {
            //vars: HashSet::new(),
            current_commands: Vec::new(),
            recording_id: 1, // Start at 1, 0 means there was somehow a record without an id which
            // should not be possible
            output_buffer: Vec::new(),
        }
    }

    fn insert_command(&mut self, command: Command) {
        // 1. Empty: just push
        if self.current_commands.is_empty() {
            self.current_commands.push(command);
            return;
        }

        // 2. Binary search for the slot after the last duplicate, then insert
        let pos = self.current_commands.partition_point(|c| c <= &command);
        self.current_commands.insert(pos, command);
    }

    fn insert_commands(&mut self, cameras: Vec<ast::Camera>) {
        for camera in cameras {
            self.insert_camera_commands(camera);
        }
    }

    fn insert_camera_commands(&mut self, camera: ast::Camera) {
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

                    self.insert_command(command);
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
                        self.insert_command(command);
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
                            record_id: Some(self.recording_id),
                        };
                        self.recording_id += 1;
                        self.insert_command(command);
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
                            record_id: Some(self.recording_id),
                        };

                        self.recording_id += 1;
                        self.insert_command(command);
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
                            record_id: Some(self.recording_id),
                            is_stop: false,
                        };

                        self.recording_id += 1;
                        self.insert_command(command);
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
                        record_id: Some(self.recording_id),
                    };
                    self.recording_id += 1;
                    self.insert_command(command);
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
                        record_id: Some(self.recording_id),
                    };
                    self.recording_id += 1;
                    self.insert_command(command);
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
                        record_id: Some(self.recording_id),
                    };
                    self.insert_command(command);
                    self.recording_id += 1;
                }
            }
        }
    }

    pub fn interpret(&mut self) {
        /* TODO
         * Run while !current_commands.is_empty()
         * execute and add commands based on the update_period
         * update in_use_timstamps based on what is in and not in the vector
         * execute, and put it in the vector
         */
        while !self.current_commands.is_empty() {
            // This is only safe because we check in the line above if it is empty
            if super::current_time() >= self.current_commands[0].timestamp {
                let command = self.current_commands.remove(0);
                self.execute(command);
            } else {
                std::thread::sleep(Duration::from_millis(10));
            }
        }
    }

    fn execute(&mut self, command: Command) {
        let timestamp = super::current_time();

        if let Err(error) = send_command(&command) {
            eprintln!(
                "Error: could not send command to {}:{}: {error}",
                command.camera_config.ip(),
                command.camera_config.port()
            );
        }

        if command.is_stop {
            let id = command.record_id;
            if matches!(
                command.function,
                ast::Function::Action(ast::Action::Continuous(ast::ContinuousAction::Record))
            ) {
                let (hours, minutes, seconds) = ast::timestamp_to_time(timestamp);
                self.output_buffer.push(format!(
                    "{} stopped recording id: {} at {hours:02}:{minutes:02}:{seconds:02} timestamp: {timestamp}",
                    command.camera_id,
                    id.unwrap_or(0)
                ));
            }
            return;
        }

        match &command.function {
            ast::Function::Wait(_) => {}
            ast::Function::Action(ast::Action::Static(action)) => {
                let message = match action {
                    ast::StaticAction::Snapshot => "took snapshot",
                    ast::StaticAction::MicToggle => "toggled microphone",
                    ast::StaticAction::ToggleTimestamp => "toggled timestamp",
                };
                self.output_buffer
                    .push(format!("{} {message}: at {timestamp}", command.camera_id));
                let (hours, minutes, seconds) = ast::timestamp_to_time(timestamp);
                self.output_buffer.push(format!(
                    "{} {message} at {hours:02}:{minutes:02}:{seconds:02} timestamp: {timestamp}",
                    command.camera_id
                ));
            }
            ast::Function::Action(ast::Action::Continuous(ast::ContinuousAction::Record)) => {
                // This should always be there for any ContinuousAction
                let id = command.record_id.unwrap_or(0);
                let (hours, minutes, seconds) = ast::timestamp_to_time(timestamp);
                self.output_buffer.push(format!(
                    "{} started recording id: {} at {hours:02}:{minutes:02}:{seconds:02} timestamp: {timestamp}",
                    command.camera_id,
                    id
                ));
            }
            ast::Function::Loop(_)
            | ast::Function::ScheduledAction { .. }
            | ast::Function::ScheduledLoop { .. } => {}
        }

        let update_period = command.update_period.as_ref().map(ast::Time::to_seconds);

        match command.loop_type.clone() {
            Some(ast::Loop::StaticEvery { .. }) => {
                if let Some(period) = update_period {
                    let mut next_command = command;
                    next_command.timestamp += period;
                    self.insert_command(next_command);
                }
            }
            Some(ast::Loop::Continuous) => {
                let mut stop_command = command.clone();
                stop_command.timestamp += RECORDING_CLIP_SECONDS;
                stop_command.is_stop = true;
                self.insert_command(stop_command);

                let mut next_command = command;
                next_command.timestamp += RECORDING_CLIP_SECONDS;
                next_command.record_id = Some(self.recording_id);
                self.recording_id += 1;
                self.insert_command(next_command);
            }
            Some(ast::Loop::ContinuousFor { action, duration }) => {
                let remaining = duration.to_seconds();
                let clip_duration = remaining.min(RECORDING_CLIP_SECONDS);

                let mut stop_command = command.clone();
                stop_command.timestamp += clip_duration;
                stop_command.is_stop = true;
                self.insert_command(stop_command);

                if remaining > RECORDING_CLIP_SECONDS {
                    let mut next_command = command;
                    next_command.timestamp += RECORDING_CLIP_SECONDS;
                    next_command.record_id = Some(self.recording_id);
                    self.recording_id += 1;
                    next_command.loop_type = Some(ast::Loop::ContinuousFor {
                        action,
                        duration: ast::Time {
                            value: remaining - RECORDING_CLIP_SECONDS,
                            unit: ast::TimeUnit::Seconds,
                        },
                    });
                    self.insert_command(next_command);
                }
            }
            Some(ast::Loop::ActionEveryFor {
                action,
                duration,
                every,
            }) => match action {
                ast::Action::Continuous(_) => {
                    let remaining = duration.to_seconds();
                    let clip_duration = remaining.min(RECORDING_CLIP_SECONDS);

                    let mut stop_command = command.clone();
                    stop_command.timestamp += clip_duration;
                    stop_command.is_stop = true;
                    self.insert_command(stop_command);

                    if remaining > RECORDING_CLIP_SECONDS {
                        let mut continuation = command.clone();
                        continuation.timestamp += RECORDING_CLIP_SECONDS;
                        continuation.record_id = Some(self.recording_id);
                        self.recording_id += 1;
                        continuation.loop_type = Some(ast::Loop::ContinuousFor {
                            action: ast::ContinuousAction::Record,
                            duration: ast::Time {
                                value: remaining - RECORDING_CLIP_SECONDS,
                                unit: ast::TimeUnit::Seconds,
                            },
                        });
                        continuation.update_period = None;
                        self.insert_command(continuation);
                    }

                    if let Some(period) = update_period {
                        let mut next_command = command.clone();
                        next_command.timestamp += period;
                        next_command.record_id = Some(self.recording_id);
                        self.recording_id += 1;
                        self.insert_command(next_command);
                    }
                }
                ast::Action::Static(_) => {
                    if let Some(period) = update_period {
                        let next_duration = ast::Time {
                            value: (duration.to_seconds().saturating_sub(period)),
                            unit: ast::TimeUnit::Seconds,
                        };

                        if next_duration.value == 0 {
                            return;
                        }
                        let mut next_command = command.clone();
                        next_command.timestamp += period;
                        let new_loop = ast::Loop::ActionEveryFor {
                            action,
                            duration: next_duration,
                            every,
                        };
                        next_command.loop_type = Some(new_loop);
                        self.insert_command(next_command);
                    }
                }
            },
            None => {}
        }
    }

    pub fn output(&self) -> &[String] {
        &self.output_buffer
    }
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;
    use std::net::TcpListener;
    use std::thread;

    #[test]
    fn interpreter_output_includes_camera_identifier() {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = thread::spawn(move || {
            for _ in 0..4 {
                let (mut stream, _) = listener.accept().unwrap();
                let mut message = String::new();
                stream.read_to_string(&mut message).unwrap();
            }
        });

        let camera_config = || {
            ast::Config::default()
                .with_ip("127.0.0.1".to_string())
                .with_port(port)
        };
        let camera1 = ast::Camera::new(
            "camera1",
            camera_config(),
            vec![
                ast::Function::Action(ast::Action::Static(ast::StaticAction::MicToggle)),
                ast::Function::Loop(ast::Loop::ContinuousFor {
                    action: ast::ContinuousAction::Record,
                    duration: ast::Time::new(1, ast::TimeUnit::Seconds),
                }),
            ],
        );
        let camera2 = ast::Camera::new(
            "camera2",
            camera_config(),
            vec![ast::Function::Action(ast::Action::Static(
                ast::StaticAction::MicToggle,
            ))],
        );
        let mut interpreter = SsmileInterpreter::new();
        interpreter.insert_commands(vec![camera1, camera2]);
        interpreter.interpret();
        server.join().unwrap();

        assert!(
            interpreter
                .output()
                .iter()
                .any(|line| line.starts_with("camera1 toggled microphone"))
        );
        assert!(
            interpreter
                .output()
                .iter()
                .any(|line| line.starts_with("camera1 started recording"))
        );
        assert!(
            interpreter
                .output()
                .iter()
                .any(|line| line.starts_with("camera2 toggled microphone"))
        );
    }

    #[test]
    fn continuous_record_schedules_the_next_clip_and_returns() {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut message = String::new();
            stream.read_to_string(&mut message).unwrap();
        });

        let camera = ast::Camera::new(
            "camera1",
            ast::Config::default()
                .with_ip("127.0.0.1".to_string())
                .with_port(port),
            vec![ast::Function::Loop(ast::Loop::Continuous)],
        );
        let mut interpreter = SsmileInterpreter::new();
        interpreter.insert_commands(vec![camera]);
        let first_clip = interpreter.current_commands.remove(0);
        let clip_start = first_clip.timestamp;
        interpreter.execute(first_clip);
        server.join().unwrap();

        assert_eq!(interpreter.current_commands.len(), 2);
        let clip_end = &interpreter.current_commands[0];
        let next_clip = &interpreter.current_commands[1];
        assert!(clip_end.is_stop);
        assert_eq!(clip_end.timestamp, clip_start + RECORDING_CLIP_SECONDS);
        assert_eq!(clip_end.record_id, Some(1));
        assert!(!next_clip.is_stop);
        assert_eq!(next_clip.timestamp, clip_start + RECORDING_CLIP_SECONDS);
        assert_eq!(next_clip.record_id, Some(2));
        assert_eq!(next_clip.loop_type, Some(ast::Loop::Continuous));
    }

    #[test]
    fn limited_recording_is_split_into_unique_five_minute_clips() {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut message = String::new();
            stream.read_to_string(&mut message).unwrap();
        });

        let timestamp = super::super::current_time();
        let mut interpreter = SsmileInterpreter::new();
        interpreter.recording_id = 2;
        interpreter.execute(Command {
            timestamp,
            function: ast::Function::Action(ast::Action::Continuous(ast::ContinuousAction::Record)),
            camera_id: "camera1".to_string(),
            camera_config: ast::Config::default()
                .with_ip("127.0.0.1".to_string())
                .with_port(port),
            update_period: None,
            loop_type: Some(ast::Loop::ContinuousFor {
                action: ast::ContinuousAction::Record,
                duration: ast::Time::new(7, ast::TimeUnit::Minutes),
            }),
            is_stop: false,
            record_id: Some(1),
        });
        server.join().unwrap();

        assert_eq!(interpreter.current_commands.len(), 2);
        assert!(interpreter.current_commands[0].is_stop);
        assert_eq!(interpreter.current_commands[0].timestamp, timestamp + 300);
        assert_eq!(interpreter.current_commands[0].record_id, Some(1));
        assert!(!interpreter.current_commands[1].is_stop);
        assert_eq!(interpreter.current_commands[1].timestamp, timestamp + 300);
        assert_eq!(interpreter.current_commands[1].record_id, Some(2));
        assert_eq!(
            interpreter.current_commands[1].loop_type,
            Some(ast::Loop::ContinuousFor {
                action: ast::ContinuousAction::Record,
                duration: ast::Time::new(120, ast::TimeUnit::Seconds),
            })
        );
    }
}
