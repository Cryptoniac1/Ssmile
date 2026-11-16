mod direct;
mod network;

const CHOSEN_PORT: u16 = 9000;

pub fn start_simulator(args: Vec<String>) -> i32 {
    println!("Starting camera simulator");
    let mut code: i32 = 0;

    match args.get(2).map(|s| s.as_str()) {
        Some("network") => {
            println!("Simulating as network camera");
            let _ = run_onvif_sim(Some(CHOSEN_PORT));
        }
        Some("direct") => {
            println!("Simulating as direct attached camera");
            direct::start_direct_simulator();
        }
        _ => {
            println!("Please specify mode of simulator");
            println!("{} simulator <mode>", args[0]);
            println!("Available modes are: network, direct");
            code = 1;
        }
    }
    code
}

pub fn run_onvif_sim(port: Option<u16>) -> std::io::Result<()> {
    let listener = network::bind("0.0.0.0", port)?;
    network::serve(listener)
}

#[test]
fn test_invalid_simulator_function_call() {
    let args: Vec<String> = vec![
        "program".to_string(),
        "simulator".to_string(),
        "unknown".to_string(),
    ];
    assert_eq!(start_simulator(args), 1);
}
