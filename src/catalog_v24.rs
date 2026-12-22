//! Fixtures for the v24 round.
#![allow(dead_code, unused_variables, clippy::all)]

use std::fmt;

/// Changes that are not breaking.
pub mod nb {
    use super::*;

    /// Function that gains must_use.
    pub fn mu() -> u32 {
        1
    }
    /// Function that gains inline.
    pub fn inl() {}
    /// Function that becomes const.
    pub fn cf() -> u32 {
        1
    }
    /// Trait whose method gains a default body.
    pub trait Defb {
        /// The method.
        fn m(&self);
    }
    /// Trait that gains a method with a default body.
    pub trait Gains {
        /// The first method.
        fn a(&self) {}
    }
    /// Function whose bound is loosened.
    pub fn loose<T: Clone + fmt::Debug>(x: T) {}
    /// Constant whose reference lifetime is spelled out.
    pub const GREETING: &str = "hi";
    /// Struct whose method names its own type.
    pub struct SelfP;
    impl SelfP {
        /// The method.
        pub fn same(&self, o: &SelfP) {}
    }
    /// Struct whose private field becomes public.
    pub struct Priv {
        /// The public field.
        pub a: u32,
        /// The second field.
        pub b: u32,
    }
    /// Struct that gains a derive.
    #[derive(Debug)]
    pub struct Dbg;
    /// Function that becomes deprecated.
    #[deprecated]
    pub fn dep() {}
    /// Struct that gains an associated constant.
    pub struct Ac;
    impl Ac {
        /// The first constant.
        pub const ONE: u32 = 1;
        /// The second constant.
        pub const TWO: u32 = 2;
    }
    /// Struct that gains a default type parameter.
    pub struct Dflt<T = u32>(pub T);
    /// Function that relaxes the Sized bound.
    pub fn unsz<T: ?Sized>(x: &T) {}
    /// Module with two items.
    pub mod gl {
        /// First item.
        pub struct G1;
        /// Second item.
        pub struct G2;
    }
    /// Re-export of the items.
    pub use self::gl::*;
}

/// Changes that are breaking.
pub mod br {
    use super::*;

    /// Function that becomes unsafe.
    pub fn uns() {}
    /// Function that becomes async.
    pub fn asy() -> u32 {
        1
    }
    /// Function whose parameter becomes a mutable reference.
    pub fn refm(x: &u32) {}
    /// Struct that becomes non-exhaustive.
    pub struct Ne {
        /// The field.
        pub a: u32,
    }
    /// Trait that gains a required method.
    pub trait Req {
        /// The first method.
        fn a(&self);
    }
    /// Function that gains a type parameter.
    pub fn gadd(x: u32) {}
    /// Function whose error type changes.
    pub fn errt() -> Result<u32, String> {
        Ok(1)
    }
    /// Function that loses const.
    pub const fn lc() -> u32 {
        1
    }
    /// Constant that becomes a static.
    pub const CS: u32 = 1;
    /// Tuple struct that gains a field.
    pub struct Tup(pub u32);
}
