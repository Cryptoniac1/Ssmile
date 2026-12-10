use super::*;
use std::io::Read;
use std::net::TcpListener;
use std::path::Path;
use std::process;
use std::sync::atomic::{AtomicUsize, Ordering as AtomicOrdering};

// ---------------------------------------------------------------- helpers

fn secs(value: u64) -> ast::Time {
    ast::Time {
        value,
        unit: ast::TimeUnit::Seconds,
    }
}

fn config() -> ast::Config {
    ast::Config::new("/tmp/out".to_string())
        .with_date("2026-01-02".to_string())
        .with_time(ast::ClockTime::new(3, 4, 5).unwrap())
}

/// The only place that builds an `ast::Program`; adjust here if it has more fields.
fn program(cameras: Vec<ast::Camera>) -> ast::Program {
    ast::Program { cameras }
}

fn camera(functions: Vec<ast::Function>) -> ast::Camera {
    ast::Camera::new("cam1", config(), functions)
}

fn run(functions: Vec<ast::Function>) -> (Vec<Command>, u64) {
    program_to_vector(&program(vec![camera(functions)]))
}

const SNAPSHOT: ast::Action = ast::Action::Static(ast::StaticAction::Snapshot);
const RECORD: ast::Action = ast::Action::Continuous(ast::ContinuousAction::Record);

fn command(timestamp: u64, id: &str) -> Command {
    Command {
        timestamp,
        function: ast::Function::Action(SNAPSHOT),
        camera_id: id.to_string(),
        camera_config: config(),
        update_period: None,
        loop_type: None,
        is_stop: false,
        record_id: None,
    }
}

// ---------------------------------------------------------------- queue ordering

#[test]
fn insert_command_sorts_by_timestamp_and_keeps_ties_in_insertion_order() {
    let mut queue = Vec::new();
    for (timestamp, id) in [(20, "c"), (10, "a"), (30, "d"), (10, "b")] {
        insert_command(&mut queue, command(timestamp, id));
    }
    let ids: Vec<&str> = queue.iter().map(|c| c.camera_id.as_str()).collect();
    assert_eq!(ids, ["a", "b", "c", "d"]);
}

// ---------------------------------------------------------------- AST -> commands

#[test]
fn empty_program_produces_no_commands() {
    let (commands, next_id) = program_to_vector(&program(vec![]));
    assert!(commands.is_empty());
    assert_eq!(next_id, 0);
}

#[test]
fn immediate_action_is_stamped_now_and_takes_an_id() {
    let before = super::super::current_time();
    let (commands, next_id) = run(vec![ast::Function::Action(RECORD)]);
    let after = super::super::current_time();

    assert_eq!(commands.len(), 1);
    let c = &commands[0];
    assert!((before..=after).contains(&c.timestamp));
    assert_eq!(c.function, ast::Function::Action(RECORD));
    assert_eq!(
        (c.camera_id.as_str(), c.record_id, c.is_stop),
        ("cam1", Some(0), false)
    );
    assert_eq!((&c.update_period, &c.loop_type), (&None, &None));
    assert_eq!(c.camera_config, config());
    assert_eq!(next_id, 1);
}

#[test]
fn wait_takes_no_id() {
    let (commands, next_id) = run(vec![ast::Function::Wait(secs(5))]);
    assert_eq!(commands[0].function, ast::Function::Wait(secs(5)));
    assert_eq!(commands[0].record_id, None);
    assert_eq!(next_id, 0);
}

/// Pins CURRENT behaviour: `wait` does not delay the functions after it.
#[test]
fn wait_does_not_delay_following_functions() {
    let (commands, _) = run(vec![
        ast::Function::Wait(secs(3600)),
        ast::Function::Action(SNAPSHOT),
    ]);
    assert!(commands[1].timestamp - commands[0].timestamp < 5);
}

#[test]
fn static_every_becomes_a_repeating_action_without_an_id() {
    let loop_type = ast::Loop::StaticEvery {
        action: ast::StaticAction::Snapshot,
        every: secs(7),
    };
    let (commands, next_id) = run(vec![ast::Function::Loop(loop_type.clone())]);

    assert_eq!(commands[0].function, ast::Function::Action(SNAPSHOT));
    assert_eq!(commands[0].update_period, Some(secs(7)));
    assert_eq!(commands[0].loop_type, Some(loop_type));
    assert_eq!(commands[0].record_id, None);
    assert_eq!(next_id, 0);
}

#[test]
fn recording_loops_start_a_recording_with_an_id() {
    let loops = [
        ast::Loop::Continuous,
        ast::Loop::ContinuousFor {
            action: ast::ContinuousAction::Record,
            duration: secs(9),
        },
        ast::Loop::ActionEveryFor {
            action: RECORD,
            every: secs(60),
            duration: secs(9),
        },
    ];
    for loop_type in loops {
        let (commands, next_id) = run(vec![ast::Function::Loop(loop_type.clone())]);
        assert_eq!(
            commands[0].function,
            ast::Function::Action(RECORD),
            "{loop_type:?}"
        );
        assert_eq!(commands[0].loop_type, Some(loop_type.clone()));
        assert_eq!(commands[0].record_id, Some(0));
        assert_eq!(next_id, 1);
    }
}

#[test]
fn scheduled_action_is_relative_to_program_start() {
    let at = ast::At::new(
        ast::Time {
            value: 2,
            unit: ast::TimeUnit::Minutes,
        },
        "t",
    );
    let (commands, _) = run(vec![ast::Function::ScheduledAction {
        action: SNAPSHOT,
        at,
    }]);
    assert_eq!(
        commands[0].timestamp,
        super::super::program_start_time() + 120
    );
    assert_eq!(commands[0].function, ast::Function::Action(SNAPSHOT));
}

#[test]
fn scheduled_loops_map_to_their_action_and_period() {
    let cases = [
        (
            ast::Loop::StaticEvery {
                action: ast::StaticAction::Snapshot,
                every: secs(4),
            },
            SNAPSHOT,
            Some(secs(4)),
        ),
        (ast::Loop::Continuous, RECORD, None),
        (
            ast::Loop::ContinuousFor {
                action: ast::ContinuousAction::Record,
                duration: secs(9),
            },
            RECORD,
            None,
        ),
        (
            ast::Loop::ActionEveryFor {
                action: SNAPSHOT,
                every: secs(2),
                duration: secs(8),
            },
            SNAPSHOT,
            Some(secs(2)),
        ),
    ];
    for (loop_type, action, period) in cases {
        let at = ast::At::new(
            ast::Time {
                value: 1,
                unit: ast::TimeUnit::Hours,
            },
            "t",
        );
        let (commands, _) = run(vec![ast::Function::ScheduledLoop {
            loop_type: loop_type.clone(),
            at,
        }]);
        assert_eq!(
            commands[0].timestamp,
            super::super::program_start_time() + 3600
        );
        assert_eq!(
            commands[0].function,
            ast::Function::Action(action),
            "{loop_type:?}"
        );
        assert_eq!(commands[0].update_period, period);
        assert_eq!(commands[0].loop_type, Some(loop_type));
    }
}

#[test]
fn ids_are_unique_across_cameras() {
    let record = || vec![ast::Function::Action(RECORD)];
    let cameras = vec![
        ast::Camera::new("a", config(), record()),
        ast::Camera::new("b", config(), record()),
    ];
    let (commands, next_id) = program_to_vector(&program(cameras));
    let got: Vec<_> = commands
        .iter()
        .map(|c| (c.camera_id.as_str(), c.record_id))
        .collect();
    assert_eq!(got, [("a", Some(0)), ("b", Some(1))]);
    assert_eq!(next_id, 2);
}

// ---------------------------------------------------------------- code generation

#[test]
fn compile_emits_offsets_and_the_next_id() {
    let start = super::super::program_start_time();
    let out = compile(vec![command(start, "a"), command(start + 25, "b")], 42);
    assert!(out.contains("timestamp: program_start_time() + 0,"));
    assert!(out.contains("timestamp: program_start_time() + 25,"));
    assert!(out.ends_with("    ];\n    let mut recording_id: u64 = 42;\n"));
}

#[test]
fn compile_of_nothing_only_closes_the_vector() {
    assert_eq!(
        compile(vec![], 0),
        "    ];\n    let mut recording_id: u64 = 0;\n"
    );
}

#[test]
fn compile_escapes_strings() {
    let id = "cam \"front\" \\ door\n";
    let out = compile(vec![command(0, id)], 0);
    assert!(out.contains(r#"camera_id: "cam \"front\" \\ door\n".to_string(),"#));
}

// ---------------------------------------------------------------- run_compiler

fn args(extra: &[&str]) -> Vec<String> {
    ["bin", "compile"]
        .iter()
        .chain(extra)
        .map(|s| s.to_string())
        .collect()
}

/// Fresh directory per call so tests can run in parallel.
fn scratch_dir() -> PathBuf {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let n = NEXT.fetch_add(1, AtomicOrdering::SeqCst);
    let dir = std::env::temp_dir().join(format!("compiler-tests-{}-{n}", process::id()));
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn run_compiler_rejects_a_missing_argument() {
    assert_eq!(run_compiler(args(&[])), 1);
}

#[test]
fn run_compiler_rejects_an_unreadable_file() {
    let path = scratch_dir().join("does-not-exist.cam");
    assert_eq!(run_compiler(args(&[path.to_str().unwrap()])), 1);
}

#[test]
fn run_compiler_writes_nothing_on_a_parse_error() {
    let dir = scratch_dir();
    let path = dir.join("bad.cam");
    fs::write(&path, "}}} this is not a program {{{").unwrap();
    assert_eq!(run_compiler(args(&[path.to_str().unwrap()])), 1);
    assert!(!dir.join("bad.rs").exists());
}

// ---------------------------------------------------------------- the generated program

fn rustc(source: &Path, binary: &Path, test_harness: bool) {
    let mut cmd = process::Command::new(std::env::var("RUSTC").unwrap_or_else(|_| "rustc".into()));
    cmd.args(["--edition", "2021", "-A", "warnings"])
        .arg(source)
        .arg("-o")
        .arg(binary);
    if test_harness {
        cmd.arg("--test");
    }
    let out = cmd.output().expect("could not run rustc");
    assert!(
        out.status.success(),
        "generated code does not compile:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
}

/// Every AST variant must render to Rust that compiles.
#[test]
fn every_variant_generates_compilable_code() {
    let record = ast::ContinuousAction::Record;
    let loops = vec![
        ast::Loop::StaticEvery {
            action: ast::StaticAction::MicToggle,
            every: secs(1),
        },
        ast::Loop::Continuous,
        ast::Loop::ContinuousFor {
            action: record,
            duration: secs(1),
        },
        ast::Loop::ActionEveryFor {
            action: RECORD,
            every: secs(1),
            duration: secs(1),
        },
    ];
    let mut functions = vec![
        ast::Function::Wait(ast::Time {
            value: 1,
            unit: ast::TimeUnit::Hours,
        }),
        ast::Function::Wait(ast::Time {
            value: 1,
            unit: ast::TimeUnit::Minutes,
        }),
        ast::Function::Action(SNAPSHOT),
        ast::Function::Action(ast::Action::Static(ast::StaticAction::ToggleTimestamp)),
        ast::Function::ScheduledAction {
            action: RECORD,
            at: ast::At::new(secs(1), "a\"b"),
        },
    ];
    for l in loops {
        functions.push(ast::Function::Loop(l.clone()));
        functions.push(ast::Function::ScheduledLoop {
            loop_type: l,
            at: ast::At::new(secs(1), "x"),
        });
    }
    let (mut commands, next_id) = run(functions.clone());
    // `compile` never emits some variants as a command's function; render them too.
    for f in functions {
        let mut c = command(commands[0].timestamp, "raw");
        c.function = f;
        insert_command(&mut commands, c);
    }
    let dir = scratch_dir();
    let source = dir.join("all.rs");
    fs::write(
        &source,
        format!("{PREFIX}{}{SUFFIX}", compile(commands, next_id)),
    )
    .unwrap();
    rustc(&source, &dir.join("all"), false);
}

/// Runs the generated scheduler's `execute` directly, so long delays need no waiting.
#[test]
fn generated_scheduler_logic() {
    let dir = scratch_dir();
    let source = dir.join("runtime.rs");
    let body = compile(vec![], 0);
    fs::write(
        &source,
        format!(
            "{PREFIX}{body}{SUFFIX}\n{}",
            include_str!("runtime_tests.rs")
        ),
    )
    .unwrap();
    let binary = dir.join("runtime");
    rustc(&source, &binary, true);

    let out = process::Command::new(&binary).output().unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
}

/// Compile, run, and read what a camera would receive over TCP. Takes about 1-2 s.
#[test]
fn generated_program_sends_commands_end_to_end() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let port = listener.local_addr().unwrap().port();

    let camera = ast::Camera::new(
        "porch",
        config().with_port(port),
        vec![
            ast::Function::Action(SNAPSHOT),
            ast::Function::Loop(ast::Loop::ContinuousFor {
                action: ast::ContinuousAction::Record,
                duration: secs(1),
            }),
        ],
    );
    let (commands, next_id) = program_to_vector(&program(vec![camera]));
    let dir = scratch_dir();
    let source = dir.join("e2e.rs");
    fs::write(
        &source,
        format!("{PREFIX}{}{SUFFIX}", compile(commands, next_id)),
    )
    .unwrap();
    let binary = dir.join("e2e");
    rustc(&source, &binary, false);

    let mut child = process::Command::new(&binary)
        .stdout(process::Stdio::piped())
        .spawn()
        .unwrap();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
    let mut messages = Vec::new();
    while messages.len() < 3 {
        match listener.accept() {
            Ok((mut stream, _)) => {
                stream.set_nonblocking(false).unwrap();
                let mut text = String::new();
                stream.read_to_string(&mut text).unwrap();
                messages.push(text);
            }
            Err(_) if std::time::Instant::now() < deadline => {
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            Err(error) => {
                let _ = child.kill();
                panic!("only received {messages:?}: {error}");
            }
        }
    }
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success());

    for m in &messages {
        assert!(m.ends_with('\n') && m.contains("camera_id=porch"), "{m}");
    }
    assert!(messages[0].contains("Static(Snapshot)") && messages[0].contains("is_stop=false"));
    assert!(messages[1].contains("Continuous(Record)") && messages[1].contains("is_stop=false"));
    assert!(
        messages[2].contains("is_stop=true") && messages[2].trim_end().ends_with("record_id=1")
    );

    let log = String::from_utf8(out.stdout).unwrap();
    for expected in [
        "porch took snapshot",
        "porch started recording id: 1",
        "porch stopped recording id: 1",
    ] {
        assert!(log.contains(expected), "missing {expected:?} in:\n{log}");
    }
}
