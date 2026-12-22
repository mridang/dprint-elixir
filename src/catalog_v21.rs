//! Fixtures for the v21 round.
#![allow(dead_code, unused_variables, clippy::all)]

use std::marker::PhantomData;

/// Changes that are not breaking.
pub mod nb {
    use super::*;

    /// Function that loosens a bound.
    pub fn loosen<T: Clone>(a: T) {}
    /// Function that drops an explicit lifetime.
    pub fn drop_lt(a: &str) -> &str {
        a
    }
    /// Trait that gains a generic method for sized types.
    pub trait GenSized {
        /// New method.
        fn g<T>(&self, a: T)
        where
            Self: Sized,
        {
        }
    }
    /// Tuple struct with a private field that gains another.
    pub struct TupHidden(u32, u32);
    /// Struct that gains a Default impl.
    pub struct GainsDefaultImpl;

    impl Default for GainsDefaultImpl {
        fn default() -> Self {
            GainsDefaultImpl
        }
    }
    /// Struct that gains PartialEq.
    #[derive(PartialEq)]
    pub struct GainsEq;
    /// Struct whose crate-private field becomes public.
    pub struct FieldVis {
        pub a: u32,
    }
    /// Function that becomes async.
    pub async fn fut() -> u32 {
        1
    }
    /// Struct whose method becomes const.
    pub struct ConstM;

    impl ConstM {
        /// The method.
        pub const fn m(&self) -> u32 {
            1
        }
    }
    /// Struct whose method takes a shared receiver.
    pub struct RecvM;

    impl RecvM {
        /// The method.
        pub fn m(&self) {}
    }
    /// Enum that gains Clone.
    #[derive(Clone)]
    pub enum GainsClone {
        /// The a.
        A,
    }
    /// Struct that gains Eq and Hash.
    #[derive(PartialEq, Eq, Hash)]
    pub struct GainsEqHash;
    /// Struct that is the target of a new re-export.
    pub struct Target;
    /// Module that gains a re-export.
    pub mod alias_home {
        pub use super::Target;
    }
    /// Struct that loosens a bound on an impl.
    pub struct Gated<T>(pub T);

    impl<T> Gated<T> {
        /// The method.
        pub fn get(&self) -> &T {
            &self.0
        }
    }
    /// Struct that gains a default const parameter.
    pub struct Cg<const N: usize = 4>;
    /// Function that loosens a where clause.
    pub fn wh<T>(a: T)
    where
        T: Clone,
    {
    }
    /// Struct that gains must_use.
    #[must_use]
    pub struct GainsMustUse;
    mod priv_b {
        /// Struct reached through a private module.
        pub struct Ren;
    }
    pub use self::priv_b::Ren;
    /// Struct that gains Send.
    pub struct NoSend(*const u8);

    unsafe impl Send for NoSend {}
    /// Function whose impl Trait parameter becomes generic.
    pub fn ia<T: Clone>(a: T) {}
    /// Trait whose method parameter is renamed.
    pub trait ParamRen {
        /// The method.
        fn m(&self, fresh: u32);
    }
    /// Alias that gains a default type parameter.
    pub type TA<T = u32> = Vec<T>;
}

/// Breaking changes.
pub mod fb {
    use super::*;

    /// Function that tightens a bound.
    pub fn tighten<T: Clone>(a: T) {}
    /// Struct that gains a lifetime parameter.
    pub struct GainsLt {
        _p: PhantomData<u32>,
    }
    /// Trait that gains a required method.
    pub trait ReqNew {}
    /// Enum whose struct variant gains a field.
    pub enum VarAdd {
        /// The a.
        A {
            /// The x.
            x: u32,
        },
    }
    /// Tuple struct that gains a public field.
    pub struct Tup2(pub u32);
    /// Struct that gains a public field.
    pub struct Exh {
        /// The a.
        pub a: u32,
    }
    /// Enum that becomes non-exhaustive.
    pub enum GainsNonExh {
        /// The a.
        A,
    }
    /// Enum whose tuple variant fields reorder.
    pub enum TupVar {
        /// The a.
        A(u32, String),
    }
    /// Function whose impl Trait bound changes.
    pub fn it(a: impl Clone) {}
    /// Struct that loses a const parameter.
    pub struct Cg2<const N: usize, const M: usize>;
    /// Trait that becomes unsafe.
    pub trait UT {}
    /// Function that becomes async.
    pub fn af() -> u32 {
        1
    }
    /// Function that becomes crate-private.
    pub fn to_crate() {}
    mod inner21 {
        /// Struct that is re-exported elsewhere.
        pub struct Rex;
    }
    pub use self::inner21::Rex;
    /// Module that receives the re-export.
    pub mod elsewhere {}
    /// Iterator whose item type changes.
    pub struct It;

    impl Iterator for It {
        type Item = u32;
        fn next(&mut self) -> Option<u32> {
            None
        }
    }
    /// Trait whose associated const type changes.
    pub trait CT {
        /// The const.
        const C: u32;
    }
    /// Struct that loses Clone.
    #[derive(Clone)]
    pub struct DrClone;
    /// Struct that loses Debug.
    #[derive(Debug)]
    pub struct DrDebug;
    /// Struct that loses PartialEq.
    #[derive(PartialEq)]
    pub struct DrEq;
    /// Struct that loses Sync.
    pub struct SyncLoss {
        _p: PhantomData<u32>,
    }
    /// Function whose error type changes.
    pub fn res() -> Result<u32, String> {
        Ok(1)
    }
    /// Struct whose method takes a mutable receiver.
    pub struct RecvB;

    impl RecvB {
        /// The method.
        pub fn m(&self) {}
    }
    /// Struct whose field type changes.
    pub struct FieldTy {
        /// The a.
        pub a: u32,
    }
    /// Function that stops being const.
    pub const fn cf() -> u32 {
        1
    }
    /// Function whose parameter becomes owned.
    pub fn sp(a: &str) {}
    /// Struct that gains a bound.
    pub struct Bounded<T>(pub T);
}
