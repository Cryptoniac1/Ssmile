use std::collections::HashSet;
use std::cmp::Ordering;
use super::ast;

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

struct Command {
    timestamp: u64,
    function: ast::Function,
    camera: ast::Camera,
    update_period: Option<ast::Time>,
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
    vars: HashSet<String>,
    current_commands: Vec<Command>,
    in_use_timestamps: Vec<u64>,
}

impl SsmileInterpreter {
    pub fn new() -> Self {
        Self {
            vars: HashSet::new(),
            current_commands: Vec::new(),
            in_use_timestamps: Vec::new(),
        }
    }

    fn insert_commands(&mut self, camera: ast::Camera ) {
        for f in camera.program.functions {
            match f {
                ast::Function::Wait(T) => {
                    unimplemented!();
                },
                ast::Function::Loop(l) => {
                    // StaticEvery {
                    //     action: StaticAction,
                    //     every: Time,
                    // },
                    // ContinuousFor {
                    //     action: ContinuousAction,
                    //     duration: Time,
                    // },
                    // ActionEveryFor {
                    //     action: Action,
                    //     every: Time,
                    //     duration: Time,
                    // },
                    match l {
                        ast::Loop::StaticEvery {action: a, every: e} => {
                            let action = ast::Action::Static(a);
                            let function = ast::Function::Action(action);
                            let timestamp = super::current_time();
                            let update_period = Some(e); 

                            let command = Command {
                                timestamp,
                                function,
                                camera,
                                update_period,
                                
                            };
                            self.current_commands.push(command);
                            self.in_use_timestamps.push(timestamp);
                        },

                        ast::Loop::ContinuousFor {action: a, duration: d} => {
                            let action = ast::Action::Continuous(a);
                            let function = ast::Function::Action(action);
                            let timestamp = super::current_time();
                            let update_period = None; 

                            let command = Command {
                                timestamp,
                                function,
                                camera,
                                update_period,
                                
                            };
                            self.current_commands.push(command);
                        },
                        _ => {
                            unimplemented!();
                        }
                    }
                },
                ast::Function::Action(A) => {
                    unimplemented!();
                },
                //ast::Function::ScheduledAction(A, T) => {
                _ => {
                    unimplemented!();
                },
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

        
        unimplemented!();
    }
}
