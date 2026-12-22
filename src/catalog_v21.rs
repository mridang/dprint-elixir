//! Fixtures for the v21 round.
#![allow(dead_code, unused_variables, clippy::all)]

use std::marker::PhantomData;

/// Changes that are not breaking.
pub mod nb {
    use super::*;

    /// Function that loosens a bound.
    pub fn loosen<T: Clone + Send>(a: T) {}
    /// Function that drops an explicit lifetime.
    pub fn drop_lt<'a>(a: &'a str) -> &'a str {
        a
    }
    /// Trait that gains a generic method for sized types.
    pub trait GenSized {}
    /// Tuple struct with a private field that gains another.
    pub struct TupHidden(u32);
    /// Struct that gains a Default impl.
    pub struct GainsDefaultImpl;
    /// Struct that gains PartialEq.
    pub struct GainsEq;
    /// Struct whose crate-private field becomes public.
    pub struct FieldVis {
        pub(crate) a: u32,
    }
    /// Function that becomes async.
    pub fn fut() -> impl std::future::Future<Output = u32> {
        async { 1 }
    }
    /// Struct whose method becomes const.
    pub struct ConstM;

    impl ConstM {
        /// The method.
        pub fn m(&self) -> u32 {
            1
        }
    }
    /// Struct whose method takes a shared receiver.
    pub struct RecvM;

    impl RecvM {
        /// The method.
        pub fn m(&mut self) {}
    }
    /// Enum that gains Clone.
    pub enum GainsClone {
        /// The a.
        A,
    }
    /// Struct that gains Eq and Hash.
    #[derive(PartialEq)]
    pub struct GainsEqHash;
    /// Struct that is the target of a new re-export.
    pub struct Target;
    /// Module that gains a re-export.
    pub mod alias_home {}
    /// Struct that loosens a bound on an impl.
    pub struct Gated<T>(pub T);

    impl<T: Clone> Gated<T> {
        /// The method.
        pub fn get(&self) -> &T {
            &self.0
        }
    }
    /// Struct that gains a default const parameter.
    pub struct Cg<const N: usize>;
    /// Function that loosens a where clause.
    pub fn wh<T>(a: T)
    where
        T: Clone + std::fmt::Debug,
    {
    }
    /// Struct that gains must_use.
    pub struct GainsMustUse;
    /// Function that is hidden and removed.
    #[doc(hidden)]
    pub fn hidden_gone() {}
    mod priv_a {
        /// Struct reached through a private module.
        pub struct Ren;
    }
    pub use self::priv_a::Ren;
    /// Struct that gains Send.
    pub struct NoSend(*const u8);
    /// Function whose impl Trait parameter becomes generic.
    pub fn ia(a: impl Clone) {}
    /// Trait whose method parameter is renamed.
    pub trait ParamRen {
        /// The method.
        fn m(&self, old: u32);
    }
    /// Alias that gains a default type parameter.
    pub type TA<T> = Vec<T>;
}

/// Breaking changes.
pub mod fb {
    use super::*;

    /// Function that tightens a bound.
    pub fn tighten<T: Clone + Send>(a: T) {}
    /// Struct that gains a lifetime parameter.
    pub struct GainsLt<'a> {
        _p: PhantomData<&'a u32>,
    }
    /// Trait that gains a required method.
    pub trait ReqNew {
        /// New method.
        fn m(&self);
    }
    /// Enum whose struct variant gains a field.
    pub enum VarAdd {
        /// The a.
        A {
            /// The x.
            x: u32,
            /// The y.
            y: u32,
        },
    }
    /// Tuple struct that gains a public field.
    pub struct Tup2(pub u32, pub u32);
    /// Struct that gains a public field.
    pub struct Exh {
        /// The a.
        pub a: u32,
        /// The b.
        pub b: u32,
    }
    /// Enum that becomes non-exhaustive.
    #[non_exhaustive]
    pub enum GainsNonExh {
        /// The a.
        A,
    }
    /// Enum whose tuple variant fields reorder.
    pub enum TupVar {
        /// The a.
        A(String, u32),
    }
    /// Function whose impl Trait bound changes.
    pub fn it(a: impl Copy) {}
    /// Struct that loses a const parameter.
    pub struct Cg2<const N: usize>;
    /// Trait that becomes unsafe.
    pub unsafe trait UT {}
    /// Function that becomes async.
    pub async fn af() -> u32 {
        1
    }
    /// Function that becomes crate-private.
    pub(crate) fn to_crate() {}
    mod inner21 {
        /// Struct that is re-exported elsewhere.
        pub struct Rex;
    }

    /// Module that receives the re-export.
    pub mod elsewhere {
        pub use super::inner21::Rex;
    }
    /// Iterator whose item type changes.
    pub struct It;

    impl Iterator for It {
        type Item = u64;
        fn next(&mut self) -> Option<u64> {
            None
        }
    }
    /// Trait whose associated const type changes.
    pub trait CT {
        /// The const.
        const C: u64;
    }
    /// Struct that loses Clone.
    pub struct DrClone;
    /// Struct that loses Debug.
    pub struct DrDebug;
    /// Struct that loses PartialEq.
    pub struct DrEq;
    /// Struct that loses Sync.
    pub struct SyncLoss {
        _p: PhantomData<std::cell::Cell<u32>>,
    }
    /// Function whose error type changes.
    pub fn res() -> Result<u32, u32> {
        Ok(1)
    }
    /// Struct whose method takes a mutable receiver.
    pub struct RecvB;

    impl RecvB {
        /// The method.
        pub fn m(&mut self) {}
    }
    /// Struct whose field type changes.
    pub struct FieldTy {
        /// The a.
        pub a: i32,
    }
    /// Function that stops being const.
    pub fn cf() -> u32 {
        1
    }
    /// Function whose parameter becomes owned.
    pub fn sp(a: String) {}
    /// Struct that gains a bound.
    pub struct Bounded<T: Clone>(pub T);
}
