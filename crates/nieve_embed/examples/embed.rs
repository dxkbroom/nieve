//! A host that provides `engine::world` and checks a script before running it. `main` is public
//! so `tests/engine.rs` runs it too.
use indoc::indoc;
use nieve_embed::{Engine, Error, HostPackage};

pub fn main() -> Result<(), Error> {
    let mut engine = Engine::new();
    let world = indoc! {r#"
        pub struct Player { name: String }

        pub function spawn(_ player: Player) -> Int;
    "#};
    engine.register_host(HostPackage::new("engine").module("world", world))?;
    let script = indoc! {r#"
        #![scope::import(engine::world, members: [spawn])]
        #![scope::import(engine::world, types: [Player])]

        function joined(name: String) -> Int {
            spawn(Player(name: name))
        }
    "#};
    engine.load("joined.nv", script);
    for diagnostic in engine.check("joined.nv")? {
        println!("{diagnostic}");
    }
    for call in engine.host_calls("joined.nv")? {
        println!("calls {call}");
    }
    Ok(())
}
