//! A hash map implementation for `no_std` environments.
//!
//! It uses open addressing with linear probing and a small FNV-1a hasher.
//! The API is a subset of [`std::collections::HashMap`].

use alloc::vec::Vec;
use core::borrow::Borrow;
use core::fmt;
use core::hash::{Hash, Hasher};
use core::ops::Index;

const INITIAL_CAPACITY: usize = 8;

const FNV_OFFSET_BASIS: u64 = 0xcbf2_9ce4_8422_2325;
const FNV_PRIME: u64 = 0x0000_0100_0000_01b3;

struct FnvHasher(u64);

impl Default for FnvHasher {
    fn default() -> Self {
        Self(FNV_OFFSET_BASIS)
    }
}

impl Hasher for FnvHasher {
    fn finish(&self) -> u64 {
        self.0
    }

    fn write(&mut self, bytes: &[u8]) {
        for byte in bytes {
            self.0 ^= u64::from(*byte);
            self.0 = self.0.wrapping_mul(FNV_PRIME);
        }
    }
}

fn make_hash<Q: Hash + ?Sized>(key: &Q) -> u64 {
    let mut hasher = FnvHasher::default();
    key.hash(&mut hasher);
    hasher.finish()
}

#[derive(Clone)]
enum Slot<K, V> {
    Empty,
    Deleted,
    Full(K, V),
}

/// A hash map implemented with open addressing and linear probing.
pub struct HashMap<K, V> {
    table: Vec<Slot<K, V>>,
    len: usize,
    tombstones: usize,
}

impl<K, V> HashMap<K, V> {
    /// Creates an empty `HashMap`.
    pub const fn new() -> Self {
        Self {
            table: Vec::new(),
            len: 0,
            tombstones: 0,
        }
    }

    /// Creates an empty `HashMap` with at least the specified capacity.
    pub fn with_capacity(capacity: usize) -> Self {
        let capacity = capacity.max(INITIAL_CAPACITY).next_power_of_two();
        let mut table = Vec::with_capacity(capacity);
        table.resize_with(capacity, || Slot::Empty);
        Self {
            table,
            len: 0,
            tombstones: 0,
        }
    }

    /// Returns the number of elements in the map.
    pub fn len(&self) -> usize {
        self.len
    }

    /// Returns `true` if the map contains no elements.
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Returns the number of elements the map can hold without reallocating.
    pub fn capacity(&self) -> usize {
        self.table.len()
    }

    /// Clears the map, removing all key-value pairs.
    pub fn clear(&mut self) {
        self.table.clear();
        self.len = 0;
        self.tombstones = 0;
    }

    /// Reserves capacity for at least `additional` more elements.
    pub fn reserve(&mut self, additional: usize)
    where
        K: Hash,
    {
        let needed = self.len.saturating_add(additional);
        if needed * 4 >= self.table.len() * 3 {
            let new_cap = needed
                .saturating_mul(2)
                .max(INITIAL_CAPACITY)
                .next_power_of_two();
            self.resize(new_cap);
        }
    }

    fn resize(&mut self, new_capacity: usize)
    where
        K: Hash,
    {
        let new_capacity = new_capacity.max(INITIAL_CAPACITY).next_power_of_two();
        if new_capacity <= self.table.len() {
            return;
        }

        let mut new_table = Vec::with_capacity(new_capacity);
        new_table.resize_with(new_capacity, || Slot::Empty);
        let old_table = core::mem::replace(&mut self.table, new_table);
        self.len = 0;
        self.tombstones = 0;

        for slot in old_table {
            if let Slot::Full(key, value) = slot {
                let hash = make_hash(&key);
                let mask = self.table.len() - 1;
                let mut idx = hash as usize & mask;
                while !matches!(self.table[idx], Slot::Empty) {
                    idx = (idx + 1) & mask;
                }
                self.table[idx] = Slot::Full(key, value);
                self.len += 1;
            }
        }
    }

    fn find_slot<Q>(&self, hash: u64, key: &Q) -> Option<usize>
    where
        K: Borrow<Q>,
        Q: Hash + Eq + ?Sized,
    {
        if self.table.is_empty() {
            return None;
        }
        let mask = self.table.len() - 1;
        let mut idx = hash as usize & mask;
        for _ in 0..self.table.len() {
            match &self.table[idx] {
                Slot::Empty => return None,
                Slot::Full(k, _) if k.borrow() == key => return Some(idx),
                _ => {}
            }
            idx = (idx + 1) & mask;
        }
        None
    }

    /// Inserts a key-value pair into the map.
    ///
    /// If the map did not have this key present, `None` is returned. If it did,
    /// the old value is returned.
    pub fn insert(&mut self, key: K, value: V) -> Option<V>
    where
        K: Hash + Eq,
    {
        let hash = make_hash(&key);

        if self.table.is_empty() {
            self.resize(INITIAL_CAPACITY);
        } else if (self.len + self.tombstones + 1) * 4 >= self.table.len() * 3 {
            self.resize(self.table.len() * 2);
        }

        let mask = self.table.len() - 1;
        let mut idx = hash as usize & mask;
        let mut first_deleted = None;

        for _ in 0..self.table.len() {
            match core::mem::replace(&mut self.table[idx], Slot::Deleted) {
                Slot::Empty => {
                    let insert_at = first_deleted.unwrap_or(idx);
                    if first_deleted.is_some() {
                        // `idx` is the probe terminator and must stay empty.
                        self.table[idx] = Slot::Empty;
                        self.tombstones -= 1;
                    }
                    self.table[insert_at] = Slot::Full(key, value);
                    self.len += 1;
                    return None;
                }
                Slot::Deleted => {
                    if first_deleted.is_none() {
                        first_deleted = Some(idx);
                    }
                }
                Slot::Full(k, v) => {
                    if k == key {
                        self.table[idx] = Slot::Full(k, value);
                        return Some(v);
                    }
                    self.table[idx] = Slot::Full(k, v);
                }
            }
            idx = (idx + 1) & mask;
        }

        // The table always keeps at least one empty slot, so this is only a
        // defensive fallback for a corrupt state.
        None
    }

    /// Returns a reference to the value corresponding to the key.
    pub fn get<Q>(&self, key: &Q) -> Option<&V>
    where
        K: Borrow<Q>,
        Q: Hash + Eq + ?Sized,
    {
        let hash = make_hash(key);
        self.find_slot(hash, key).and_then(|idx| match &self.table[idx] {
            Slot::Full(_, value) => Some(value),
            _ => None,
        })
    }

    /// Returns a mutable reference to the value corresponding to the key.
    pub fn get_mut<Q>(&mut self, key: &Q) -> Option<&mut V>
    where
        K: Borrow<Q>,
        Q: Hash + Eq + ?Sized,
    {
        let hash = make_hash(key);
        let idx = self.find_slot(hash, key)?;
        match &mut self.table[idx] {
            Slot::Full(_, value) => Some(value),
            _ => None,
        }
    }

    /// Returns `true` if the map contains a value for the specified key.
    pub fn contains_key<Q>(&self, key: &Q) -> bool
    where
        K: Borrow<Q>,
        Q: Hash + Eq + ?Sized,
    {
        self.get(key).is_some()
    }

    /// Removes a key from the map, returning the value at the key if it was
    /// previously in the map.
    pub fn remove<Q>(&mut self, key: &Q) -> Option<V>
    where
        K: Borrow<Q>,
        Q: Hash + Eq + ?Sized,
    {
        let hash = make_hash(key);
        let idx = self.find_slot(hash, key)?;
        match core::mem::replace(&mut self.table[idx], Slot::Deleted) {
            Slot::Full(_, value) => {
                self.len -= 1;
                self.tombstones += 1;
                Some(value)
            }
            _ => None,
        }
    }

    /// An iterator visiting all key-value pairs in arbitrary order.
    pub fn iter(&self) -> Iter<'_, K, V> {
        Iter {
            iter: self.table.iter(),
        }
    }

    /// An iterator visiting all key-value pairs in arbitrary order, with
    /// mutable references to the values.
    pub fn iter_mut(&mut self) -> IterMut<'_, K, V> {
        IterMut {
            iter: self.table.iter_mut(),
        }
    }

    /// An iterator visiting all keys in arbitrary order.
    pub fn keys(&self) -> Keys<'_, K, V> {
        Keys { iter: self.iter() }
    }

    /// An iterator visiting all values in arbitrary order.
    pub fn values(&self) -> Values<'_, K, V> {
        Values { iter: self.iter() }
    }

    /// An iterator visiting all values mutably in arbitrary order.
    pub fn values_mut(&mut self) -> ValuesMut<'_, K, V> {
        ValuesMut {
            iter: self.iter_mut(),
        }
    }
}

impl<K, V> Default for HashMap<K, V> {
    fn default() -> Self {
        Self::new()
    }
}

impl<K: Clone, V: Clone> Clone for HashMap<K, V> {
    fn clone(&self) -> Self {
        Self {
            table: self.table.clone(),
            len: self.len,
            tombstones: self.tombstones,
        }
    }
}

impl<K: fmt::Debug, V: fmt::Debug> fmt::Debug for HashMap<K, V> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_map().entries(self.iter()).finish()
    }
}

impl<K: Eq + Hash, V: PartialEq> PartialEq for HashMap<K, V> {
    fn eq(&self, other: &Self) -> bool {
        self.len == other.len
            && self
                .iter()
                .all(|(key, value)| other.get(key).map_or(false, |v| *value == *v))
    }
}

impl<K: Eq + Hash, V: Eq> Eq for HashMap<K, V> {}

impl<K, V, Q> Index<&Q> for HashMap<K, V>
where
    K: Borrow<Q>,
    Q: Hash + Eq + ?Sized,
{
    type Output = V;

    fn index(&self, key: &Q) -> &V {
        self.get(key).expect("no entry found for key")
    }
}

impl<K: Hash + Eq, V> FromIterator<(K, V)> for HashMap<K, V> {
    fn from_iter<I: IntoIterator<Item = (K, V)>>(iter: I) -> Self {
        let mut map = Self::new();
        for (key, value) in iter {
            map.insert(key, value);
        }
        map
    }
}

impl<K: Hash + Eq, V> Extend<(K, V)> for HashMap<K, V> {
    fn extend<I: IntoIterator<Item = (K, V)>>(&mut self, iter: I) {
        for (key, value) in iter {
            self.insert(key, value);
        }
    }
}

/// An iterator over the entries of a [`HashMap`].
pub struct Iter<'a, K, V> {
    iter: core::slice::Iter<'a, Slot<K, V>>,
}

impl<'a, K, V> Iterator for Iter<'a, K, V> {
    type Item = (&'a K, &'a V);

    fn next(&mut self) -> Option<Self::Item> {
        loop {
            match self.iter.next()? {
                Slot::Full(key, value) => return Some((key, value)),
                _ => {}
            }
        }
    }
}

impl<K, V> Clone for Iter<'_, K, V> {
    fn clone(&self) -> Self {
        Self {
            iter: self.iter.clone(),
        }
    }
}

/// A mutable iterator over the entries of a [`HashMap`].
pub struct IterMut<'a, K, V> {
    iter: core::slice::IterMut<'a, Slot<K, V>>,
}

impl<'a, K, V> Iterator for IterMut<'a, K, V> {
    type Item = (&'a K, &'a mut V);

    fn next(&mut self) -> Option<Self::Item> {
        loop {
            match self.iter.next()? {
                Slot::Full(key, value) => return Some((key, value)),
                _ => {}
            }
        }
    }
}

/// An owning iterator over the entries of a [`HashMap`].
pub struct IntoIter<K, V> {
    iter: alloc::vec::IntoIter<Slot<K, V>>,
}

impl<K, V> Iterator for IntoIter<K, V> {
    type Item = (K, V);

    fn next(&mut self) -> Option<Self::Item> {
        loop {
            match self.iter.next()? {
                Slot::Full(key, value) => return Some((key, value)),
                _ => {}
            }
        }
    }
}

/// An iterator over the keys of a [`HashMap`].
pub struct Keys<'a, K, V> {
    iter: Iter<'a, K, V>,
}

impl<'a, K, V> Iterator for Keys<'a, K, V> {
    type Item = &'a K;

    fn next(&mut self) -> Option<Self::Item> {
        self.iter.next().map(|(key, _)| key)
    }
}

/// An iterator over the values of a [`HashMap`].
pub struct Values<'a, K, V> {
    iter: Iter<'a, K, V>,
}

impl<'a, K, V> Iterator for Values<'a, K, V> {
    type Item = &'a V;

    fn next(&mut self) -> Option<Self::Item> {
        self.iter.next().map(|(_, value)| value)
    }
}

/// A mutable iterator over the values of a [`HashMap`].
pub struct ValuesMut<'a, K, V> {
    iter: IterMut<'a, K, V>,
}

impl<'a, K, V> Iterator for ValuesMut<'a, K, V> {
    type Item = &'a mut V;

    fn next(&mut self) -> Option<Self::Item> {
        self.iter.next().map(|(_, value)| value)
    }
}

impl<'a, K, V> IntoIterator for &'a HashMap<K, V> {
    type Item = (&'a K, &'a V);
    type IntoIter = Iter<'a, K, V>;

    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

impl<'a, K, V> IntoIterator for &'a mut HashMap<K, V> {
    type Item = (&'a K, &'a mut V);
    type IntoIter = IterMut<'a, K, V>;

    fn into_iter(self) -> Self::IntoIter {
        self.iter_mut()
    }
}

impl<K, V> IntoIterator for HashMap<K, V> {
    type Item = (K, V);
    type IntoIter = IntoIter<K, V>;

    fn into_iter(self) -> Self::IntoIter {
        IntoIter {
            iter: self.table.into_iter(),
        }
    }
}
