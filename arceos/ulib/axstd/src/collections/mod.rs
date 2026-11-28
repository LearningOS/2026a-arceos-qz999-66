//! Collection types.
//!
//! This module mirrors `std::collections`. Most types are re-exported from
//! [`alloc::collections`]; [`HashMap`] is provided by this crate because the
//! `alloc` crate does not contain a hash map implementation.

mod hashmap;

pub use alloc::collections::*;
pub use hashmap::{
    HashMap, IntoIter, Iter, IterMut, Keys, Values, ValuesMut,
};
