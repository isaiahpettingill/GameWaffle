use super::Value;
use std::{collections::BTreeMap, rc::Rc};

// Cap dense storage per entity. Excess compiled names and names supplied by
// scripts or save files still work through the ordered, sparse map.
const LOCAL_SLOTS: usize = 64;
const GAME_SLOTS: usize = 512;

#[derive(Default)]
pub(crate) struct Layout {
    names: Vec<Rc<str>>,
    indices: BTreeMap<Rc<str>, u16>,
}

impl Layout {
    pub(crate) fn is_empty(&self) -> bool {
        self.names.is_empty()
    }

    fn index(&self, name: &str) -> Option<u16> {
        self.indices.get(name).copied()
    }

    fn bind(&mut self, name: &str, limit: usize) -> Option<u16> {
        if let Some(index) = self.index(name) {
            return Some(index);
        }
        if self.names.len() == limit {
            return None;
        }
        let index = self.names.len() as u16;
        let name: Rc<str> = Rc::from(name);
        self.names.push(name.clone());
        self.indices.insert(name, index);
        Some(index)
    }
}

#[derive(Default)]
pub(crate) struct Layouts {
    pub globals: Rc<Layout>,
    pub flags: Rc<Layout>,
    pub locals: BTreeMap<String, Rc<Layout>>,
}

impl Layouts {
    // Zero is reserved for names that did not fit the layout. Bindings never
    // change after decoding, so those instructions can go directly to the map.
    pub(super) fn bind(&mut self, local: &mut Layout, scope: u16, name: &str) -> u16 {
        let slot = match scope {
            0 | 9 | 11 | 13 => local.bind(name, LOCAL_SLOTS),
            1 | 10 | 12 | 14 => Rc::get_mut(&mut self.globals)
                .unwrap()
                .bind(name, GAME_SLOTS),
            2 => Rc::get_mut(&mut self.flags).unwrap().bind(name, GAME_SLOTS),
            _ => None,
        };
        slot.map_or(0, |index| index + 1)
    }
}

#[derive(Clone, Default)]
pub struct Variables {
    layout: Option<Rc<Layout>>,
    slots: Vec<Option<Value>>,
    occupied: usize,
    dynamic: BTreeMap<Rc<str>, Value>,
}

impl Variables {
    pub(crate) fn with_layout(layout: Option<Rc<Layout>>) -> Self {
        Self {
            layout,
            ..Self::default()
        }
    }

    fn slot_of(&self, name: &str) -> Option<usize> {
        self.layout.as_ref()?.index(name).map(usize::from)
    }

    pub(super) fn read(&self, slot: u16, name: &str) -> Option<&Value> {
        if let Some(index) = slot.checked_sub(1) {
            self.slots.get(index as usize)?.as_ref()
        } else {
            self.dynamic.get(name)
        }
    }

    pub fn get(&self, name: &str) -> Option<&Value> {
        if let Some(index) = self.slot_of(name) {
            self.slots.get(index)?.as_ref()
        } else {
            self.dynamic.get(name)
        }
    }

    pub fn contains_key(&self, name: &str) -> bool {
        self.get(name).is_some()
    }
    pub fn len(&self) -> usize {
        self.occupied + self.dynamic.len()
    }

    fn change_slot(&mut self, index: usize, value: Option<Value>) {
        if index >= self.slots.len() {
            if value.is_none() {
                return;
            }
            self.slots.resize_with(index + 1, || None);
        }
        let slot = &mut self.slots[index];
        match (slot.is_some(), value.is_some()) {
            (false, true) => self.occupied += 1,
            (true, false) => self.occupied -= 1,
            _ => {}
        }
        *slot = value;
    }

    pub(super) fn write(&mut self, slot: u16, name: &Rc<str>, value: Option<Value>) {
        if let Some(index) = slot.checked_sub(1) {
            self.change_slot(usize::from(index), value);
        } else if let Some(value) = value {
            self.dynamic.insert(name.clone(), value);
        } else {
            self.dynamic.remove(name.as_ref());
        }
    }

    pub(super) fn update_small(
        &mut self,
        slot: u16,
        name: &Rc<str>,
        calculate: impl FnOnce(i64) -> Option<i64>,
    ) -> Option<i64> {
        if let Some(index) = slot.checked_sub(1).map(usize::from) {
            let previous = self.slots.get(index).and_then(Option::as_ref);
            let old = match previous {
                Some(Value::Small(n)) => *n,
                None => 0,
                _ => return None,
            };
            let next = calculate(old)?;
            if next != 0 && previous.is_none() && self.len() >= super::VARIABLE_LIMIT {
                return None;
            }
            if let Some(Some(old)) = self.slots.get_mut(index).filter(|_| next != 0) {
                *old = Value::Small(next);
            } else {
                self.change_slot(index, (next != 0).then_some(Value::Small(next)));
            }
            return Some(next);
        }
        let at_limit = self.len() >= super::VARIABLE_LIMIT;
        use std::collections::btree_map::Entry;
        match self.dynamic.entry(name.clone()) {
            Entry::Occupied(mut entry) => {
                let Value::Small(old) = entry.get() else {
                    return None;
                };
                let next = calculate(*old)?;
                if next == 0 {
                    entry.remove();
                } else {
                    *entry.get_mut() = Value::Small(next);
                }
                Some(next)
            }
            Entry::Vacant(entry) => {
                let next = calculate(0)?;
                if next != 0 {
                    if at_limit {
                        return None;
                    }
                    entry.insert(Value::Small(next));
                }
                Some(next)
            }
        }
    }

    pub(super) fn set_or_remove(&mut self, name: Rc<str>, value: Option<Value>) {
        if let Some(index)=self.slot_of(&name){self.change_slot(index,value);}
        else if let Some(value)=value{self.dynamic.insert(name,value);}
        else{self.dynamic.remove(name.as_ref());}
    }

    pub fn insert(&mut self, name: Rc<str>, value: Value) {
        if let Some(index) = self.slot_of(&name) {
            self.change_slot(index, Some(value));
        } else {
            self.dynamic.insert(name, value);
        }
    }

    // Consumers sort at the snapshot boundary; slot order is not public.
    pub fn iter(&self) -> impl Iterator<Item = (&Rc<str>, &Value)> {
        self.slots
            .iter()
            .enumerate()
            .filter_map(|(index, value)| {
                Some((self.layout.as_ref()?.names.get(index)?, value.as_ref()?))
            })
            .chain(self.dynamic.iter())
    }

    pub fn keys(&self) -> impl Iterator<Item = &Rc<str>> {
        self.iter().map(|(name, _)| name)
    }

    pub(crate) fn replace_from(&mut self, other: Self) {
        self.slots.clear();
        self.occupied = 0;
        self.dynamic.clear();
        self.extend(other);
    }

    pub(crate) fn extend(&mut self, other: Self) {
        if let Some(layout) = other.layout {
            for (index, value) in other.slots.into_iter().enumerate() {
                if let Some(value) = value {
                    self.insert(layout.names[index].clone(), value);
                }
            }
        }
        for (name, value) in other.dynamic {
            self.insert(name, value);
        }
    }
}

impl FromIterator<(Rc<str>, Value)> for Variables {
    fn from_iter<I: IntoIterator<Item = (Rc<str>, Value)>>(items: I) -> Self {
        Self {
            dynamic: items.into_iter().collect(),
            ..Self::default()
        }
    }
}
