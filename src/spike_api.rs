//! Public API fixtures used to exercise the breaking-change check.

use std::fmt;

/// A constant that is never touched.
pub const STABLE_LIMIT: usize = 100;
/// A constant that is removed.
pub const REMOVED_LIMIT: usize = 10;
/// A constant whose value changes.
pub const CHANGED_VALUE: usize = 120;
/// A constant that is made private.
const HIDDEN_LIMIT: usize = 5;
/// A constant whose type changes.
pub const RETYPED_CONST: u64 = 7;

/// An alias that is never touched.
pub type StableAlias = u32;
/// An alias whose target changes.
pub type ChangedAlias = u64;

/// A struct that is never touched.
pub struct Stable {
    /// The identifier.
    pub id: u32,
}

/// A struct that is removed.
pub struct RemovedStruct {
    /// The identifier.
    pub id: u32,
}

/// A struct that is made private.
struct HiddenStruct {
    /// The identifier.
    pub id: u32,
}

/// A struct whose fields change.
pub struct FieldHolder {
    /// Stays.
    pub kept: u32,
    /// Is removed.
    pub removed_field: u32,
    /// Changes type.
    pub retyped_field: u64,
    /// Is made private.
    hidden_field: u32,
}

/// An enum whose variants change.
pub enum Kind {
    /// Stays.
    Kept,
    /// Is removed.
    RemovedVariant,
    /// Stays.
    Other,
}

/// An enum that is removed.
pub enum RemovedEnum {
    /// First.
    One,
    /// Second.
    Two,
}

/// A trait whose methods change.
pub trait Speaker {
    /// Stays.
    fn speak(&self) -> String;
    /// Is removed.
    fn removed_method(&self);
    /// Changes its parameter type.
    fn retyped_method(&self, n: u32);
}

/// A trait that is removed.
pub trait RemovedTrait {
    /// Does something.
    fn go(&self);
}

/// A struct with an inherent impl.
pub struct Worker;

impl Worker {
    /// Stays.
    pub fn new() -> Worker {
        Worker
    }

    /// Stays.
    pub fn kept(&self) -> u32 {
        1
    }

    /// Is removed.
    pub fn removed_method(&self) {}

    /// Changes its parameter type.
    pub fn retyped_param(&self, n: u32) -> u32 {
        n
    }

    /// Gains a required parameter.
    pub fn added_param(&self) {}

    /// Loses a parameter.
    pub fn removed_param(&self, a: u32, b: u32) -> u32 {
        a + b
    }

    /// Changes its return type.
    pub fn retyped_return(&self) -> u32 {
        1
    }

    /// Is renamed.
    pub fn old_method_name(&self) {}

    /// Is made private.
    fn hidden_method(&self) {}

    fn private_method(&self) -> u32 {
        1
    }
}

/// Stays.
pub fn kept_fn(a: u32) -> u32 {
    a
}

/// Is removed.
pub fn removed_fn() {}

/// Changes its parameter type.
pub fn retyped_param_fn(a: u32) -> u32 {
    a
}

/// Gains a required parameter.
pub fn added_param_fn(a: u32) -> u32 {
    a
}

/// Loses a parameter.
pub fn removed_param_fn(a: u32, b: u32) -> u32 {
    a + b
}

/// Changes its return type.
pub fn retyped_return_fn() -> u32 {
    1
}

/// Is renamed.
pub fn old_fn_name() {}

/// Is made private.
fn hidden_fn() {}

/// Only its documentation changes.
pub fn doc_only_fn() {}

fn private_fn(a: u32) -> u32 {
    a
}

pub(crate) fn crate_fn() {}

struct PrivateStruct {
    x: u32,
}

const PRIVATE_CONST: u32 = 1;

/// Implements a standard trait that is later dropped.
pub struct Printer;

impl Printer {
    /// Renders the printer.
    pub fn render(&self) -> String {
        "printer".to_string()
    }
}

/// Implements `Speaker`, later replaced by another trait.
pub struct Plain;

impl RemovedTrait for Plain {
    fn go(&self) {}
}

impl Plain {
    /// Speaks.
    pub fn speak(&self) -> String {
        String::new()
    }

    fn removed_method(&self) {}

    fn retyped_method(&self, _n: u32) {}
}
