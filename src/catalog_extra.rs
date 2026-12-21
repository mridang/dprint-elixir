//! Extra combinations.
#![allow(dead_code, unused_variables, clippy::all)]

/// Extra items.
pub mod ex {
    /// Struct whose Clone impl is removed.
    pub struct ManualClone;
    mod inner {
        /// Type that is re-exported under an alias.
        pub struct Aliased;
    }
    pub use self::inner::Aliased as NewAlias;
    /// Struct whose associated constant is removed.
    pub struct Assoc;

    impl Assoc {
        /// Associated function that becomes a method.
        pub fn new(&self) -> Assoc {
            Assoc
        }
        /// Method that becomes an associated function.
        pub fn make() -> u32 {
            1
        }
    }
    /// Trait that gains a generic method.
    pub trait DynSafe {
        /// The method.
        fn m(&self);
        /// Generic method.
        fn g<T>(&self, a: T) {}
    }
    /// Enum whose discriminant changes.
    #[repr(u8)]
    pub enum Disc {
        /// The a.
        A = 2,
    }
    /// Struct whose fields change.
    pub struct Fields {
        /// Optional becomes required.
        pub opt: u32,
        /// Array length changes.
        pub arr: [u8; 8],
    }
    /// Closure parameter changes.
    pub fn closure(f: impl Fn(u64)) {}
    /// Slice element changes.
    pub fn slice(a: &[u64]) {}
    /// Trait object gains Send.
    pub fn dynbox(a: Box<dyn Fn() + Send>) {}
    /// Function that becomes hidden.
    #[doc(hidden)]
    pub fn to_hidden() {}
    /// Trait whose default type parameter is removed.
    pub trait Defaulted<T> {}
    /// Alias whose target changes.
    pub type Res<T> = Result<T, u32>;
}
