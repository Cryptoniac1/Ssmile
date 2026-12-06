const PREFIX: &str = r#"
use std::cmp::Ordering;
use std::env;
use std::fs;
use std::io::Write;
use std::net::{TcpStream, ToSocketAddrs};
use std::path::PathBuf;
use std::process::exit;
use std::sync::OnceLock;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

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

// Return the current unix time in seconds
fn current_time() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("Time went backwards")
        .as_secs()
}

#[derive(Debug, Clone)]
struct Command {
    timestamp: u64,
    function: Function,
    camera_id: String,
    camera_config: Config,
    update_period: Option<Time>,
    loop_type: Option<Loop>,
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
"#;

pub fn run_compiler(args: Vec<String>) -> i32 {
    let mut code: i32 = 0;
    // This is completely unimplemented as of yet
    match args[2].as_str() {
        "filler" => {
            // this is to make cargo shut up
            code = 1
        }
        _ => {
            println!("Error: Unknown file");
        }
    }
    println!("Running the compiler");
    code
}
