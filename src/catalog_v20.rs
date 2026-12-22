//! Fixtures for the v20 round.
#![allow(dead_code, unused_variables, clippy::all)]

use std::collections::{BTreeMap, HashMap};
use std::marker::PhantomData;

/// Changes that are not breaking.
pub mod nb {
    use super::*;

    /// Function that stays.
    pub fn anchor() {}
    /// Function whose body changes.
    pub fn body() -> u32 {
        1
    }
    /// Function that is renamed privately.
    pub fn uses_private() -> u32 {
        private_old()
    }
    fn private_old() -> u32 {
        1
    }
    /// Function that is first.
    pub fn first() {}
    /// Function that is second.
    pub fn second() {}
    /// Function whose doc changes.
    pub fn doc() {}
    /// Function that becomes const.
    pub const fn_marker: u32 = 0;
    /// Function that becomes const fn.
    pub fn to_const() -> u32 {
        1
    }
    /// Function that stops being unsafe.
    pub unsafe fn to_safe() {}
    /// Function whose parameter is renamed.
    pub fn rename(old: u32) {}
    /// Function whose mutable reference parameter becomes shared.
    pub fn widen_ref(a: &mut u32) {}
    /// Function whose boxed parameter loses Send.
    pub fn widen_box(a: Box<dyn Fn() + Send>) {}
    /// Function whose return type becomes a concrete iterator.
    pub fn narrow_iter() -> impl Iterator<Item = u32> {
        vec![1u32].into_iter()
    }
    /// Function whose boxed return gains Send.
    pub fn narrow_box() -> Box<dyn Fn()> {
        Box::new(|| {})
    }
    /// Function whose returned string gets a static lifetime.
    pub fn narrow_str<'a>() -> &'a str {
        "a"
    }
    /// Function that gains a lifetime parameter.
    pub fn gains_lifetime(a: &str) -> usize {
        a.len()
    }
    /// Function that becomes public.
    pub(crate) fn to_pub() {}
    /// Function that gains deprecation.
    pub fn deprecated() {}
    /// Function that gains must_use.
    pub fn must_use() -> u32 {
        1
    }
    /// Function that gains inline.
    pub fn inlined() {}
    /// Struct that gains a type parameter with a default.
    pub struct DefaultParam<T> {
        v: T,
    }
    /// Struct that gains Debug.
    pub struct Derived;
    /// Struct that gains Copy.
    #[derive(Clone)]
    pub struct Copyable;
    /// Struct that gains a Display impl.
    pub struct Printable;
    /// Struct that gains a private field.
    pub struct PrivField {
        v: u32,
    }
    /// Struct whose private field is renamed.
    pub struct PrivRename {
        old: u32,
    }
    /// Non-exhaustive struct that gains a public field.
    #[non_exhaustive]
    pub struct OpenStruct {
        /// The a.
        pub a: u32,
    }
    /// Non-exhaustive enum that gains a variant.
    #[non_exhaustive]
    pub enum Open {
        /// The a.
        A,
    }
    /// Struct that gains a method.
    pub struct Methods;
    /// Trait that gains a provided method.
    pub trait Prov {}
    /// Trait that gains an associated const with a default.
    pub trait ConstDefault {}
    /// Trait whose method gains a default body.
    pub trait GainsDefault {
        /// The method.
        fn m(&self);
    }
    /// Trait that loses a supertrait.
    pub trait LosesSuper: Clone {}
    /// Struct that loses a bound.
    pub struct Unbound<T: Clone>(pub T);
    /// Struct that stops being non-exhaustive.
    #[non_exhaustive]
    pub struct StopsNonExh {
        /// The a.
        pub a: u32,
    }
    /// Constant whose value changes.
    pub const VALUE: u32 = 1;
    /// Function that moves into a submodule and stays re-exported.
    pub fn moved() {}
    /// Function that is renamed and keeps the old name as an alias.
    pub fn old_name() {}
    /// Constructor that gains a builder.
    pub struct Cfg {
        /// The a.
        pub a: u32,
    }
    /// Module that gains new items.
    pub mod grows {
        /// Function that stays.
        pub fn stays() {}
        /// Function that is new.
        pub fn fresh() {}
    }
    /// Function that is new.
    pub fn added() {}
    /// Struct that is new.
    pub struct NewStruct;
    /// Enum that is new.
    pub enum NewEnum {
        /// The a.
        A,
    }
    /// Trait that is new.
    pub trait NewTrait {}
    /// Constant that is new.
    pub const NEW_CONST: u32 = 1;
    /// Static that is new.
    pub static NEW_STATIC: u32 = 1;
    /// Alias that is new.
    pub type NewAlias = u32;
    /// Module that is new.
    pub mod new_mod {}
    /// Macro that is new.
    #[macro_export]
    macro_rules! new_macro {
        () => {};
    }
    /// Function behind a feature.
    #[cfg(feature = "extra")]
    pub fn gated() {}
    /// Hidden function.
    #[doc(hidden)]
    pub fn hidden_new() {}
    /// Enum that is new and non-exhaustive.
    #[non_exhaustive]
    pub enum NewOpen {
        /// The a.
        A,
    }
    // ANCHOR-ADD
}

/// Fresh breaking changes.
pub mod fb {
    use super::*;

    /// Struct that loses Send.
    pub struct AutoSend {
        /// The value.
        pub v: u32,
        _p: PhantomData<u32>,
    }
    /// Enum whose struct variant field is renamed.
    pub enum VarField {
        /// The a.
        A {
            /// The x.
            x: u32,
        },
    }
    /// Function whose map parameter changes type.
    pub fn map_param(a: HashMap<String, u32>) {}
    /// Struct whose field changes from Vec to boxed slice.
    pub struct VecField {
        /// The items.
        pub items: Vec<u32>,
    }
    /// Struct whose tuple field becomes private.
    pub struct TupPriv(pub u32);
    /// Non-exhaustive enum that loses a variant.
    #[non_exhaustive]
    pub enum OpenLoses {
        /// The a.
        A,
        /// The b.
        B,
    }
    /// Struct whose method becomes unsafe.
    pub struct Meth;

    impl Meth {
        /// The method.
        pub fn m(&self) {}
    }
    /// Trait that loses an associated type.
    pub trait LosesType {
        /// The type.
        type T;
    }
    /// Trait that loses an associated const.
    pub trait LosesConst {
        /// The const.
        const C: u32;
    }
    /// Trait whose method gains a generic parameter.
    pub trait MethodGeneric {
        /// The method.
        fn m(&self, a: u32);
    }
    /// Static that becomes mutable.
    pub static STATIC: u32 = 1;
    /// Constant that becomes a static.
    pub const CONST: u32 = 1;
    /// Alias whose target changes.
    pub type Alias = u32;
    /// Enum whose repr changes.
    #[repr(u8)]
    pub enum ReprWidth {
        /// The a.
        A = 1,
    }
    /// Function whose generic parameters swap.
    pub fn generics<A, B>(a: A, b: B) {}
    /// Struct that loses a From impl.
    pub struct FromImpl;

    impl From<u32> for FromImpl {
        fn from(a: u32) -> Self {
            FromImpl
        }
    }
    /// Trait that becomes dyn-incompatible.
    pub trait NotDyn {
        /// The method.
        fn m(&self);
    }
    /// Trait that gains a Send supertrait.
    pub trait SupSend {}
    /// Struct whose generic parameters swap.
    pub struct Swapped<A, B>(pub A, pub B);
    /// Enum whose variant becomes non-exhaustive.
    pub enum VarNonExh {
        /// The a.
        A {
            /// The x.
            x: u32,
        },
    }
    /// Function that returns a vector instead of an iterator.
    pub fn ret_iter() -> impl Iterator<Item = u32> {
        vec![1u32].into_iter()
    }
    /// Function whose BTreeMap parameter becomes a HashMap.
    pub fn btree(a: BTreeMap<String, u32>) {}
    /// Function that loses a default via a trait bound on Self.
    pub trait SelfSized {
        /// The method.
        fn m(&self) -> u32
        where
            Self: Sized;
    }
}
