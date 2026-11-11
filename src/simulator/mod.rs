pub fn start_simulator(args: Vec<String>) -> i32 {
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

#[test]
fn test_invalid_simulator_function_call() {
    let args: Vec<String> = vec!["program".to_string(), "simulator".to_string(), "unknown".to_string()];
        assert_eq!(start_simulator(args), 1);
}
