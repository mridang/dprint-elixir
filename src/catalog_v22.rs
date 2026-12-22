//! Fixtures for the v22 round.
#![allow(dead_code, unused_variables, clippy::all)]

use std::marker::PhantomData;

/// Changes that are not breaking.
pub mod nb {
    use super::*;

    /// Function whose parameter gains an underscore.
    pub fn pat(_a: u32) {}
    /// Function that gains track_caller.
    #[track_caller]
    pub fn tc() {}
    /// Struct that gains a local trait impl.
    pub struct GainsImpl;
    /// New trait.
    pub trait NewTr {
        /// The method.
        fn nt(&self) {}
    }

    impl NewTr for GainsImpl {}
    /// Function whose return type gains a path.
    pub fn path_ret() -> std::vec::Vec<u32> {
        std::vec::Vec::new()
    }
    /// Struct whose private field changes type.
    pub struct PrivTy {
        /// The x.
        pub x: u32,
        hid: u64,
    }
    /// Struct that gains a From impl.
    pub struct FromU8;

    impl From<u8> for FromU8 {
        fn from(_: u8) -> Self {
            FromU8
        }
    }
    /// Constant whose expression changes.
    pub const SIX: u32 = 2 * 3;
    /// Function whose type parameter is renamed.
    pub fn gp<U>(a: U) {}
    /// Struct whose type parameter is renamed.
    pub struct GS<U>(pub U);
    /// Function whose lifetime parameter is renamed.
    pub fn lt<'b>(a: &'b str) -> &'b str {
        a
    }
    /// Struct whose const parameter is renamed.
    pub struct CgR<const N: usize>;
    /// Struct whose fields are reordered.
    pub struct Reord {
        /// The a.
        pub a: u32,
        /// The b.
        pub b: String,
    }
    /// Struct that moves into a submodule.
    pub struct MovedS;
    /// Function whose where clause moves inline.
    pub fn wh2<T>(a: T)
    where
        T: Clone,
    {
    }
    /// Function whose parameter becomes mutable.
    pub fn mutp(a: u32) {}
    /// Struct whose derives are reordered.
    #[derive(Debug, Clone)]
    pub struct DrOrder;
    /// Struct that gains a doc alias.
    pub struct Aliased;
    /// Function that becomes private from crate-private.
    pub(crate) fn crate_fn() {}
    /// Struct that gains a re-export alias.
    pub struct ReexT;
}

/// Breaking changes.
pub mod fb {
    use super::*;

    /// Struct that becomes crate-private.
    pub struct ToCrate;
    /// Struct whose method becomes private.
    pub struct PrivM;

    impl PrivM {
        /// The method.
        pub fn m(&self) {}
    }
    /// Trait whose method parameter type changes.
    pub trait TP {
        /// The method.
        fn m(&self, a: u32);
    }
    /// Enum whose variant is renamed.
    pub enum VRen {
        /// The old.
        Old,
    }
    /// Struct that loses Copy.
    #[derive(Clone, Copy)]
    pub struct LCopy;
    /// Struct that loses Default.
    pub struct LDef;

    impl Default for LDef {
        fn default() -> Self {
            LDef
        }
    }
    /// Struct that loses Hash.
    #[derive(PartialEq, Eq, Hash)]
    pub struct LHash;
    /// Static whose type changes.
    pub static ST: u32 = 1;
    /// Struct that becomes tuple-like.
    pub struct NamedT {
        /// The a.
        pub a: u32,
    }
    /// Alias that loses a parameter.
    pub type AP<T> = Vec<T>;
    /// Trait that is implemented locally.
    pub trait Loc {}
    /// Struct that loses a local trait impl.
    pub struct LLoc;

    impl Loc for LLoc {}
    /// Function whose iterator loses Send.
    pub fn itsend() -> impl Iterator<Item = u32> + Send {
        std::iter::empty()
    }
    /// Trait whose method becomes unsafe.
    pub trait UM {
        /// The method.
        fn m(&self);
    }
    /// Struct that loses its const default.
    pub struct CgD<const N: usize = 4>;
}
