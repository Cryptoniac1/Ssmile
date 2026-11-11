use std::env;
use std::process::exit;
//use std::fs::File;
//use std::io::{self, Read};

fn print_usage(name: &str, code: i32) {
    println!("Current usage supported:");
    println!("{} simulator", name);
    println!("{} compile <file>", name);
    println!("{} interpret <file>", name);
    exit(code);
}

fn start_simulator(args: Vec<String>) -> i32 {
    println!("Starting camera simulator");
    let mut code: i32 = 0;

    match args.get(2).map(|s| s.as_str()) {
        Some("network") => {
            println!("Simulating as netowrk camera");
        },
        Some("direct") => {
            println!("Simulating as direct attached camera");
        },
        _ => {
            println!("Please specify mode of simulator");
            println!("{} simulator <mode>", args[0]);
            println!("Available modes are: network, direct");
            code = 1;
        }
    }
    code
}

fn main() {
    let args: Vec<String> = env::args().collect();

    if args.len() < 2 {
        print_usage(&args[0], 0);
    } 

    match args[1].as_str() {
        "simulator" => exit(start_simulator(args.clone())),
        "interpret" => unimplemented!(),
        "compile" => unimplemented!(),
        _ => {
            println!("Error: Unsupported Command");
            print_usage(&args[0], 1);
        }
    }

}

#[test]
fn test_invalid_simulator_function_call() {
    let args: Vec<String> = vec!["program".to_string(), "simulator".to_string(), "unknown".to_string()];
        assert_eq!(start_simulator(args), 1);
}
