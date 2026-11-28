//! Headless CLI (scaffold). Real subcommands (task T-402):
//! `new`, `simulate`, `erc`, `drc`, `export`, `netlist`, `3d-export`, `mcu-build`.

fn main() {
    let args: Vec<String> = std::env::args().collect();
    println!("neocicu-cli scaffold; args: {:?}", &args[1..]);
    println!("implemented in task T-402. See docs/ and tasks/.");
}
