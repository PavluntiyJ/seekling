//! Starting with Windows: one value of the user's own `Run` key, and nothing else. No service, no scheduled task, and nothing that starts
//! the program again when it ends.

use crate::win::{delete_registry_value, registry_bytes, registry_text, set_registry_text};

/// The value called `name`, and the command it has to hold.
#[derive(Clone, Debug, Default)]
pub struct Start {
    pub name: String,
    pub line: String,
}

/// Where Windows looks for what to start, and where Task Manager notes which of them the user switched off.
#[derive(Clone, Copy)]
pub struct Keys<'a> {
    pub run: &'a str,
    pub approved: &'a str,
}

pub const KEYS: Keys = Keys {
    run: r"Software\Microsoft\Windows\CurrentVersion\Run",
    approved: r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run",
};

impl Start {
    /// Whether Windows starts exactly this program at sign-in. A value that names another copy doesn't count.
    pub fn is_on(&self, keys: Keys) -> bool {
        // An odd first byte means switched off.
        let off = |b: Vec<u8>| b.first().is_some_and(|b| b & 1 != 0);
        !self.name.is_empty()
            && registry_text(keys.run, &self.name).as_ref() == Some(&self.line)
            && !registry_bytes(keys.approved, &self.name).is_some_and(off)
    }

    /// Switches it on or off. False if Windows refused.
    pub fn set(&self, on: bool, keys: Keys) -> bool {
        // Windows passes over anything longer without a word.
        if self.name.is_empty() || (on && self.line.encode_utf16().count() > 260) {
            return false;
        }
        // The note of Task Manager would keep it off.
        delete_registry_value(keys.approved, &self.name);
        if on {
            return set_registry_text(keys.run, &self.name, &self.line) && self.is_on(keys);
        }
        delete_registry_value(keys.run, &self.name);
        !self.is_on(keys)
    }
}
