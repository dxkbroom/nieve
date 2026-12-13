//! Nieve fork: [`Op::FuelCheck`] parks when remaining fuel hits zero.

use fusevm::{ChunkBuilder, Op, VMResult, VM};

#[test]
fn fuel_check_is_noop_without_budget() {
    let mut b = ChunkBuilder::new();
    b.emit(Op::FuelCheck, 1);
    b.emit(Op::LoadInt(7), 1);
    let mut vm = VM::new(b.build());
    match vm.run() {
        VMResult::Ok(v) => assert_eq!(v.to_int(), 7),
        other => panic!("expected Ok, got {other:?}"),
    }
    assert!(!vm.take_budget());
    assert_eq!(vm.fuel(), None);
}

#[test]
fn fuel_check_decrements_and_continues() {
    let mut b = ChunkBuilder::new();
    b.emit(Op::FuelCheck, 1);
    b.emit(Op::FuelCheck, 1);
    b.emit(Op::LoadInt(1), 1);
    let mut vm = VM::new(b.build());
    vm.set_fuel(Some(2));
    match vm.run() {
        VMResult::Ok(v) => assert_eq!(v.to_int(), 1),
        other => panic!("expected Ok, got {other:?}"),
    }
    assert_eq!(vm.fuel(), Some(0));
    assert!(!vm.take_budget());
}

#[test]
fn fuel_check_parks_at_zero() {
    let mut b = ChunkBuilder::new();
    // Three checks: first two consume fuel 2 → 1 → 0; third parks.
    b.emit(Op::FuelCheck, 1);
    b.emit(Op::FuelCheck, 1);
    b.emit(Op::FuelCheck, 1);
    b.emit(Op::LoadInt(99), 1);
    let mut vm = VM::new(b.build());
    vm.set_fuel(Some(2));
    match vm.run() {
        VMResult::Halted => {}
        other => panic!("expected Halted, got {other:?}"),
    }
    assert!(vm.take_budget());
    assert_eq!(vm.fuel(), Some(0));
    // Resume past the parking check with more fuel; finish the chunk.
    vm.set_fuel(Some(1));
    vm.clear_halt();
    match vm.run() {
        VMResult::Ok(v) => assert_eq!(v.to_int(), 99),
        other => panic!("expected Ok after resume, got {other:?}"),
    }
    assert!(!vm.take_budget());
}

#[test]
fn fuel_zero_parks_on_first_check() {
    let mut b = ChunkBuilder::new();
    b.emit(Op::FuelCheck, 1);
    b.emit(Op::LoadInt(1), 1);
    let mut vm = VM::new(b.build());
    vm.set_fuel(Some(0));
    assert!(matches!(vm.run(), VMResult::Halted));
    assert!(vm.take_budget());
}

#[test]
fn fuel_survives_reset() {
    let mut b = ChunkBuilder::new();
    b.emit(Op::LoadInt(1), 1);
    let mut vm = VM::new(b.build());
    vm.set_fuel(Some(5));
    let mut b2 = ChunkBuilder::new();
    b2.emit(Op::FuelCheck, 1);
    b2.emit(Op::LoadInt(2), 1);
    vm.reset(b2.build());
    assert_eq!(vm.fuel(), Some(5));
    match vm.run() {
        VMResult::Ok(v) => assert_eq!(v.to_int(), 2),
        other => panic!("expected Ok, got {other:?}"),
    }
    assert_eq!(vm.fuel(), Some(4));
}
