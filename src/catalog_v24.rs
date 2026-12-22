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
        b: u32,
    }
    /// Struct that gains a derive.
    pub struct Dbg;
    /// Function that becomes deprecated.
    pub fn dep() {}
    /// Struct that gains an associated constant.
    pub struct Ac;
    impl Ac {
        /// The first constant.
        pub const ONE: u32 = 1;
    }
    /// Struct that gains a default type parameter.
    pub struct Dflt<T>(pub T);
    /// Function that relaxes the Sized bound.
    pub fn unsz<T>(x: &T) {}
    /// Module with two items.
    pub mod gl {
        /// First item.
        pub struct G1;
        /// Second item.
        pub struct G2;
    }
    /// Re-export of the first item.
    pub use self::gl::G1;
    /// Re-export of the second item.
    pub use self::gl::G2;
}

/// Changes that are breaking.
pub mod br {
    use super::*;

    /// Function that becomes unsafe.
    pub unsafe fn uns() {}
    /// Function that becomes async.
    pub async fn asy() -> u32 {
        1
    }
    /// Function whose parameter becomes a mutable reference.
    pub fn refm(x: &mut u32) {}
    /// Struct that becomes non-exhaustive.
    #[non_exhaustive]
    pub struct Ne {
        /// The field.
        pub a: u32,
    }
    /// Trait that gains a required method.
    pub trait Req {
        /// The first method.
        fn a(&self);
        /// The second method.
        fn b(&self);
    }
    /// Function that gains a type parameter.
    pub fn gadd<T>(x: u32) {}
    /// Function whose error type changes.
    pub fn errt() -> Result<u32, u32> {
        Ok(1)
    }
    /// Function that loses const.
    pub fn lc() -> u32 {
        1
    }
    /// Constant that becomes a static.
    pub static CS: u32 = 1;
    /// Tuple struct that gains a field.
    pub struct Tup(pub u32, pub u32);
}
