use std::{collections::VecDeque, sync::Mutex};

pub(crate) struct GeneratedCache<T> {
    limit: usize,
    entries: Mutex<VecDeque<([u8; 32], usize, T)>>,
}

impl<T: Clone> GeneratedCache<T> {
    pub(crate) const fn new(limit: usize) -> Self {
        Self { limit, entries: Mutex::new(VecDeque::new()) }
    }

    pub(crate) fn get_or_build<E>(
        &self, key: [u8; 32], build: impl FnOnce() -> Result<(T, usize), E>,
    ) -> Result<T, E> {
        if let Ok(mut entries) = self.entries.lock()
            && let Some(index) = entries.iter().position(|entry| entry.0 == key)
        {
            let entry = entries.remove(index).unwrap();
            let value = entry.2.clone();
            entries.push_back(entry);
            return Ok(value);
        }
        let (value, bytes) = build()?;
        if bytes <= self.limit
            && let Ok(mut entries) = self.entries.lock()
        {
            entries.retain(|entry| entry.0 != key);
            let mut used = entries.iter().map(|entry| entry.1).sum::<usize>();
            while used + bytes > self.limit || entries.len() >= 128 {
                used -= entries.pop_front().unwrap().1;
            }
            entries.push_back((key, bytes, value.clone()));
        }
        Ok(value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reuses_matching_entries_and_evicts_the_oldest_contents() {
        let cache = GeneratedCache::new(4);
        let key = [1; 32];
        assert_eq!(cache.get_or_build(key, || Ok::<_, ()>((vec![1; 4], 4))), Ok(vec![1; 4]));
        assert_eq!(cache.get_or_build(key, || Err(())), Ok(vec![1; 4]));
        assert_eq!(cache.get_or_build([2; 32], || Ok::<_, ()>((vec![2], 1))), Ok(vec![2]));
        assert_eq!(cache.get_or_build(key, || Err(())), Err(()));
    }
}
