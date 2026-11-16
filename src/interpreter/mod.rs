pub fn run_interpreter(args: Vec<String>) -> i32 {
    let mut code: i32 = 0;
    // This is completely unimplemented as of yet
    match args[2].as_str() {
        "filler" => {
            // this is just to make cargo shut up
            code = 1
        }
        _ => {
            println!("Error: Unknown file");
        }
    }
    println!("Running the compiler");
    code
}
