//! Verification fixture.
#![allow(dead_code, unused)]

/// Greeting.
pub const GREETING: &'static str = "hi";

/// Greeting real.
pub const GREETING_REAL: u64 = 1;

/// A type.
pub struct SelfP;
impl SelfP {
    /// Same.
    pub fn same(&self, o: &Self) {}
}

/// Other.
pub struct Other;
/// A type real.
pub struct SelfQ;
impl SelfQ {
    /// Same.
    pub fn same(&self, o: &Other) {}
}

/// Unsized.
pub fn unsz<T: ?Sized>(x: &T) {}

/// Bound.
pub fn bound<T: Clone>(x: &T) {}

/// Bound removed.
pub fn bound_rm<T>(x: &T) {}

/// Names.
pub mod nb {
    /// Inner.
    pub mod gl {
        /// G1.
        pub struct G1;
        /// G2.
        pub struct G2;
    }
    pub use self::gl::*;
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
}

/// Renames.
pub mod rn {
    /// New module.
    pub mod newmod {
        /// Inner.
        pub fn inner() {}
    }
    pub use self::newmod as oldmod;
}

/// Renames real.
pub mod rnr {
    /// New module.
    pub mod newmod {
        /// Inner.
        pub fn inner() {}
    }
}

/// Renamed.
pub fn new_fn() {}

/// Visibility.
pub(crate) fn vis() {}

/// Param added.
pub fn pa(a: i32, b: i32) {}

/// Generic added.
pub fn ga<T, U>(a: T) {}

/// Generic added.
pub fn ga2<T>(a: T) {}

/// Trait.
pub trait Tr {
    /// One.
    fn one(&self);
    /// Two.
    fn two(&self);
}

/// Trait with default.
pub trait TrD {
    /// One.
    fn one(&self);
    /// Two.
    fn two(&self) {}
}

/// Enum.
pub enum En {
    /// A.
    A,
    /// B.
    B,
}

/// Enum non exhaustive.
#[non_exhaustive]
pub enum EnNe {
    /// A.
    A,
}

/// Enum removed.
pub enum EnRm {
    /// A.
    A,
}

/// Fields.
pub struct Fs {
    /// A.
    pub a: i32,
    /// B.
    pub b: i32,
}

/// Fields removed.
pub struct FsRm {
    /// A.
    pub a: i32,
}

/// Deprecated.
#[deprecated(note = "use other")]
pub fn dep() {}

/// A much longer description of the function.
pub fn doc_only() {}

/// Const.
pub const LIMIT: i32 = 20;

/// Return.
pub fn ret() -> i64 { 0 }

/// Async.
pub async fn asy() {}

/// Unsafe.
pub unsafe fn uns() {}

/// Impl trait.
pub fn it(a: impl IntoIterator<Item = i32>) {}

/// Lifetime.
pub fn lt(a: &str) -> &str { a }

/// Unit struct.
pub struct Us(i32);

/// Mut.
pub fn mu(a: &mut Vec<i32>) {}

/// Option.
pub fn op(a: Option<i32>) {}

/// Dyn.
pub fn dy(a: Box<dyn std::fmt::Debug + Send>) {}
