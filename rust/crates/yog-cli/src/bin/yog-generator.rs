#[path = "../cli/mod.rs"]
mod cli;
#[path = "../frontend.rs"]
mod frontend;
#[path = "../service/mod.rs"]
mod service;

fn main() {
    frontend::main(frontend::Role::Generator);
}
