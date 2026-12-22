//! Fixtures for the v23 round.
#![allow(dead_code, unused_variables, clippy::all)]

use std::fmt;

/// Changes that are not breaking.
pub mod nb {
    use super::*;

    /// Trait that gains a defaulted type parameter.
    pub trait TD<X> {
        /// The method.
        fn m(&self, x: X);
    }
    /// Module that is renamed and re-exported under the old name.
    pub mod oldmod {
        /// Function in the module.
        pub fn inner() {}
    }
    /// Struct whose receiver is spelled differently.
    pub struct Recv;
    impl Recv {
        /// The method.
        pub fn m(&self) {}
    }
    /// Function whose boxed trait object gains a static bound.
    pub fn boxed() -> Box<dyn Fn()> {
        Box::new(|| {})
    }
    /// Function whose lifetime becomes elided.
    pub fn lt<'a>(a: &'a str) -> &'a str {
        a
    }
    /// Struct whose constructor returns Self.
    pub struct Ctor;
    impl Ctor {
        /// The constructor.
        pub fn new() -> Ctor {
            Ctor
        }
    }
    /// Alias whose target path changes.
    pub type AliasP = Vec<u32>;
    /// Enum whose discriminants become explicit.
    pub enum Disc {
        /// The a.
        A,
        /// The b.
        B,
    }
    /// Constant length of an array.
    pub const LEN: usize = 3;
    /// Struct with an array field.
    pub struct Arr {
        /// The points.
        pub pts: [u32; 3],
    }
    /// Static whose initializer changes.
    pub static STI: u32 = 1;
    /// Module with an item, described at more length.
    pub mod inl {
        /// Item that is re-exported.
        pub struct Item;
    }
    /// Re-export of the item.
    pub use self::inl::Item;
    /// Function that gains cold.
    #[cold]
    pub fn cold() {}
    /// Struct with a manual Clone.
    #[derive(Clone)]
    pub struct ManualClone;
    /// Enum that gains Default.
    #[derive(Default)]
    pub enum GainsDef {
        /// The first.
        #[default]
        First,
        /// The second.
        Second,
    }
    /// Struct that gains PartialOrd.
    #[derive(PartialEq, PartialOrd)]
    pub struct GainsOrd(pub u32);
    /// Struct that gains an associated constant.
    pub struct AC;
    impl AC {
        /// The constant.
        pub const NEW: u32 = 1;
    }
    /// Struct that has a trait impl in this module.
    pub struct ImplMoved;
    /// Trait for the impl.
    pub trait ImplTr {}
    mod elsewhere {
        use super::*;
        impl ImplTr for ImplMoved {}
    }
    /// Alias that gains a default.
    pub type AD<T = u32> = Vec<T>;
    /// Function whose bounds are reordered.
    pub fn bounds<T: fmt::Debug + Clone>(a: T) {}
    /// Re-exports in one order.
    pub mod reex {
        /// First.
        pub struct R1;
        /// Second.
        pub struct R2;
    }
    pub use self::reex::{R2, R1};
}

/// New macro.
#[macro_export]
macro_rules! v23_new {
    () => {};
}

/// Changes that are breaking.
pub mod br {
    use super::*;

    /// Enum whose discriminant changes.
    pub enum DV {
        /// The a.
        A = 1,
        /// The b.
        B = 2,
    }
    /// Tuple struct whose fields are reordered.
    pub struct TupR(pub u32, pub String);
    /// Struct whose type parameters are swapped.
    pub struct Pair<A, B>(pub A, pub B);
    /// Function whose array parameter length changes.
    pub fn arr(a: [u32; 3]) {}
    /// Function that becomes visible only to the parent.
    pub fn vis() {}
    /// Struct that implements Iterator.
    pub struct It;
    impl Iterator for It {
        type Item = u32;
        fn next(&mut self) -> Option<u32> {
            None
        }
    }
    /// Trait whose type parameter has a default.
    pub trait TDef<X = u32> {}
    /// Module that is renamed.
    pub mod oldname {
        /// Function in it.
        pub fn f() {}
    }
    /// Module with an item and a re-export.
    pub mod src {
        /// Item re-exported.
        pub struct Thing;
    }
    /// Re-export of the item.
    pub use self::src::Thing;
    /// Struct that moves.
    pub struct Movable;
    /// Constant that becomes a static.
    pub const CS: u32 = 1;
    /// Enum with a variant.
    pub enum EV {
        /// The variant.
        V {
            /// The field.
            x: u32,
        },
    }
    /// Function whose generic parameter narrows.
    pub fn narrow(a: impl Into<String>) {}
    /// Enum with a repr.
    #[repr(u8)]
    pub enum Rp {
        /// The a.
        A,
    }
    /// Alias whose target changes.
    pub type AT = u32;
    /// Struct with an associated function.
    pub struct AF;
    impl AF {
        /// The function.
        pub fn make() -> u32 {
            0
        }
    }
    /// Trait that is object safe.
    pub trait Obj {
        /// The method.
        fn m(&self);
    }
}
