use std::env;
use std::process::exit;
use std::sync::OnceLock;
use std::time::{SystemTime, UNIX_EPOCH};
//use std::fs::File;
//use std::io::{self, Read};

pub mod ast;

mod compiler;
mod interpreter;
mod simulator;

fn print_usage(name: &str, code: i32) {
    println!("Current usage supported:");
    println!("{} simulator", name);
    println!("{} compile <file>", name);
    println!("{} interpret <file>", name);
    exit(code);
}

// Return the current unix time in seconds
fn current_time() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("Time went backwards")
        .as_secs()
}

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

fn main() {
    let args: Vec<String> = env::args().collect();
    let _ = program_time();

    if args.len() < 2 {
        print_usage(&args[0], 0);
    }

    match args[1].as_str() {
        "simulator" => exit(simulator::start_simulator(args.clone())),
        "interpret" => {
            println!("running interpreter on code");
            exit(interpreter::run_interpreter(args));
        }
        "compile" => {
            println!("running compiler on code");
            exit(compiler::run_compiler(args));
        }
        _ => {
            println!("Error: Unsupported Command");
            print_usage(&args[0], 1);
        }
    }
}

#[test]
fn test_invalid_simulator_function_call() {
    let args: Vec<String> = vec![
        "program".to_string(),
        "simulator".to_string(),
        "unknown".to_string(),
    ];
    assert_eq!(simulator::start_simulator(args), 1);
}
