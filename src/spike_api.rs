//! Public API fixtures used to exercise the breaking-change check.

use std::fmt;

/// A constant that is never touched.
pub const STABLE_LIMIT: usize = 100;
/// A constant that is removed.
pub const REMOVED_LIMIT: usize = 10;
/// A constant whose value changes.
pub const CHANGED_VALUE: usize = 80;
/// A constant that is made private.
pub const HIDDEN_LIMIT: usize = 5;
/// A constant whose type changes.
pub const RETYPED_CONST: u32 = 7;

/// An alias that is never touched.
pub type StableAlias = u32;
/// An alias whose target changes.
pub type ChangedAlias = u32;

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
    fn retyped_method(&self, n: u64);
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
    pub fn retyped_param(&self, n: u64) -> u32 {
        n as u32
    }

    /// Gains a required parameter.
    pub fn added_param(&self, extra: u32) {}

    /// Loses a parameter.
    pub fn removed_param(&self, a: u32) -> u32 {
        a
    }

    /// Changes its return type.
    pub fn retyped_return(&self) -> u64 {
        1
    }

    /// Is renamed.
    pub fn new_method_name(&self) {}

    /// Is made private.
    pub fn hidden_method(&self) {}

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
pub fn retyped_param_fn(a: u64) -> u32 {
    a as u32
}

/// Gains a required parameter.
pub fn added_param_fn(a: u32, extra: u32) -> u32 {
    a + extra
}

/// Loses a parameter.
pub fn removed_param_fn(a: u32) -> u32 {
    a
}

/// Changes its return type.
pub fn retyped_return_fn() -> u64 {
    1
}

/// Is renamed.
pub fn new_fn_name() {}

/// Is made private.
pub fn hidden_fn() {}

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

    fn retyped_method(&self, _n: u64) {}
}
