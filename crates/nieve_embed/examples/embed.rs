//! A host that provides `engine::world` and checks a script before running it. `main` is public
//! so `tests/engine.rs` runs it too.
use nieve_embed::{Engine, Error, HostPackage};

pub fn main() -> Result<(), Error> {
    let mut engine = Engine::new();
    let world =
        "pub struct Player { name: String }\n\npub function spawn(_ player: Player) -> Int;\n";
    engine.register_host(HostPackage::new("engine").module("world", world))?;
    let script = "#![scope::import(engine::world, members: [spawn])]\n#![scope::import(engine::world, types: [Player])]\n\nfunction joined(name: String) -> Int { spawn(Player(name: name)) }\n";
    engine.load("joined.nv", script);
    for diagnostic in engine.check("joined.nv")? {
        println!("{diagnostic}");
    }
    for call in engine.host_calls("joined.nv")? {
        println!("calls {call}");
    }
    Ok(())
}
