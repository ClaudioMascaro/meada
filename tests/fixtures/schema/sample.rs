//! A sample of the facts the Rust pack stores, for the schema golden.

mod disk;
#[path = "legacy/util.rs"]
pub mod util;

use crate::disk::open;
use std::collections::{self as maps, HashMap as Map};
pub use super::*;

pub struct Store {
    n: u32,
}

pub trait Persist {
    fn describe() -> u32 {
        0
    }
}

impl Store {
    pub fn new(path: &str) -> Self {
        Self::empty((path, 1))
    }

    fn empty((name, size): (&str, u32)) -> Self {
        let run = || disk::read(name);
        run();
        Store { n: size }
    }
}

impl Persist for super::Store {}

mod inner {
    pub fn helper() {
        super::open();
        crate::util::go();
        std::mem::drop(1);
    }
}

pub fn save(store: &Store) {
    let made = Store::new("x");
    store.flush();
    made.flush();
    println!("{}", inner::helper());
}

// An item macro (#398): its definition and the braced invocations are stored facts.
macro_rules! cfg_disk {
    ($($item:item)*) => {
        $( #[cfg(feature = "disk")] $item )*
    }
}

cfg_disk! {
    pub fn sync() {}
}

// A result `?` and `.await` unwrap.
pub fn load(path: &str) -> Option<Store> {
    None
}

// Names in code the pack does not read are stored apart: a macro's arguments and body, an item a
// false `cfg` leaves out, an attribute and a callee whose name is lost.
#[cfg(feature = "off")]
fn off() {
    load("x");
}

macro_rules! twice {
    ($s:expr) => {
        $s.flush()
    };
}

#[serde(default = "inner::helper")]
fn group(made: &Store) {
    vec![load("y"), Store::new("z"), made.flush()];
    (load)("z");
}

// A function handed over by position and by a field, and the calls that run it.
struct Hooks {
    done: fn(&Store),
}

fn start(check: fn(&Store), hooks: Hooks, made: &Store) {
    check(made);
    (hooks.done)(made);
}

fn boot(made: &Store) {
    start(save, Hooks { done: save }, made);
}

// The trait takes a type, so another impl may hold the method.
impl From<u8> for Store {
    fn from(_: u8) -> Self {
        Store::new("a")
    }
}

// The type of the block has no name.
impl super::Persist for (Store, Store) {
    fn persist(&self) {}
}
