//! Verification fixture.
#![allow(dead_code, unused)]

/// Greeting.
pub const GREETING: &str = "hi";

/// Greeting real.
pub const GREETING_REAL: u32 = 1;

/// A type.
pub struct SelfP;
impl SelfP {
    /// Same.
    pub fn same(&self, o: &SelfP) {}
}

/// Other.
pub struct Other;
/// A type real.
pub struct SelfQ;
impl SelfQ {
    /// Same.
    pub fn same(&self, o: &SelfQ) {}
}

/// Unsized.
pub fn unsz<T>(x: &T) {}

/// Bound.
pub fn bound<T>(x: &T) {}

/// Bound removed.
pub fn bound_rm<T: Clone>(x: &T) {}

/// Names.
pub mod nb {
    /// Inner.
    pub mod gl {
        /// G1.
        pub struct G1;
        /// G2.
        pub struct G2;
    }
    pub use self::gl::G1;
    pub use self::gl::G2;
}

/// Names real.
pub mod nbr {
    /// Inner.
    pub mod gl {
        /// G1.
        pub struct G1;
        /// G2.
        pub struct G2;
    }
    pub use self::gl::G1;
    pub use self::gl::G2;
}

/// Renames.
pub mod rn {
    /// Old module.
    pub mod oldmod {
        /// Inner.
        pub fn inner() {}
    }
}

/// Renames real.
pub mod rnr {
    /// Old module.
    pub mod oldmod {
        /// Inner.
        pub fn inner() {}
    }
}

/// Renamed.
pub fn old_fn() {}

/// Visibility.
pub fn vis() {}

/// Param added.
pub fn pa(a: i32) {}

/// Generic added.
pub fn ga<T>(a: T) {}

/// Generic added.
pub fn ga2<T>(a: T) {}

/// Trait.
pub trait Tr {
    /// One.
    fn one(&self);
}

/// Trait with default.
pub trait TrD {
    /// One.
    fn one(&self);
}

/// Enum.
pub enum En {
    /// A.
    A,
}

/// Enum non exhaustive.
pub enum EnNe {
    /// A.
    A,
}

/// Enum removed.
pub enum EnRm {
    /// A.
    A,
    /// B.
    B,
}

/// Fields.
pub struct Fs {
    /// A.
    pub a: i32,
}

/// Fields removed.
pub struct FsRm {
    /// A.
    pub a: i32,
    /// B.
    pub b: i32,
}

/// Deprecated.
pub fn dep() {}

/// Original.
pub fn doc_only() {}

/// Const.
pub const LIMIT: i32 = 10;

/// Return.
pub fn ret() -> i32 { 0 }

/// Async.
pub fn asy() {}

/// Unsafe.
pub fn uns() {}

/// Impl trait.
pub fn it(a: Vec<i32>) {}

/// Lifetime.
pub fn lt<'a>(a: &'a str) -> &'a str { a }

/// Unit struct.
pub struct Us;

/// Mut.
pub fn mu(a: &Vec<i32>) {}

/// Option.
pub fn op(a: i32) {}

/// Dyn.
pub fn dy(a: Box<dyn std::fmt::Debug>) {}
