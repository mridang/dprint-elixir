//! Public API fixtures used to exercise the breaking-change check.

use std::fmt;

// A leading comment that shifts every line below it.
// Another one.

/// A constant that is never touched.
pub const STABLE_LIMIT: usize = 100;
/// A constant that is removed.
pub const REMOVED_LIMIT: usize = 10;
/// A constant whose value changes.
pub const CHANGED_VALUE: usize = 80;
/// A constant that is made private.
pub const HIDDEN_LIMIT: usize = 5;
/// A constant that is new.
pub const ADDED_LIMIT: usize = 3;
/// A constant whose type changes.
pub const RETYPED_CONST: u32 = 7;

/// An alias that is new.
pub type AddedAlias = u8;
/// An alias that is never touched.
pub type StableAlias = u32;
/// An alias whose target changes.
pub type ChangedAlias = u32;

/// A struct that is never touched, now with a longer documentation comment.
pub struct Stable {
    /// The identifier, documented differently.
    pub id: u32,
}

/// A struct that is new.
pub struct AddedStruct {
    /// A field.
    pub value: u32,
}

/// An enum that is new.
pub enum AddedEnum {
    /// A variant.
    Alpha,
    /// Another.
    Beta,
}

/// A trait that is new.
pub trait AddedTrait {
    /// Required.
    fn needed(&self) -> u32;
    /// Provided.
    fn provided(&self) -> u32 {
        0
    }
}

/// A struct that is removed.
pub struct RemovedStruct {
    /// The identifier.
    pub id: u32,
}

/// A struct that is made private.
pub struct HiddenStruct {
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
    pub retyped_field: u32,
    /// Is made private.
    pub hidden_field: u32,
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
    /// A new method with a default body.
    fn added_default(&self) {}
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

    /// Stays, with a new body.
    pub fn kept(&self) -> u32 {
        2
    }

    /// A new method.
    pub fn added_method(&self) -> u32 {
        3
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
    pub fn hidden_method(&self) {}

    fn private_method(&self, extra: u32) -> u64 {
        extra as u64
    }
}

/// A new function.
pub fn added_fn() {}

/// A new function with a generic parameter.
pub fn added_generic<T: Clone>(value: &T) -> T {
    value.clone()
}

/// Stays.
#[must_use]
pub fn kept_fn(a: u32) -> u32 {
    a + 0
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
pub fn hidden_fn() {}

/// Only its documentation changes, and this sentence is new.
pub fn doc_only_fn() {}

fn private_fn_renamed(a: u64, b: u64) -> u64 {
    a + b
}

pub fn crate_fn() {}

struct PrivateStruct {
    x: u64,
    y: u64,
}


/// A new module.
pub mod added_mod {
    /// A function in the new module.
    pub fn inside() {}
}

/// Implements a standard trait that is later dropped.
pub struct Printer;

impl fmt::Display for Printer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "printer")
    }
}

/// Implements `Speaker`, later replaced by another trait.
pub struct Plain;

impl Speaker for Plain {
    fn speak(&self) -> String {
        String::new()
    }

    fn removed_method(&self) {}

    fn retyped_method(&self, _n: u32) {}
}

impl Default for Worker {
    fn default() -> Worker {
        Worker
    }
}
