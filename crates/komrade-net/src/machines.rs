use crate::{MachineId, NetError};
use exn::{Result, ResultExt, bail};
use serde::{Deserialize, Serialize};
use std::io::ErrorKind;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

/// A machine this daemon trusts: it may connect, and it can be reached.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MachineEntry {
    pub name: String,
    pub id: MachineId,
    /// The relay the machine listens on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub relay_url: Option<String>,
}

#[derive(Default, Serialize, Deserialize)]
struct MachinesFile {
    #[serde(default, rename = "machine")]
    machines: Vec<MachineEntry>,
}

/// The machines a daemon trusts, kept in one file that is read on every
/// question, so an edit by hand counts at once.
#[derive(Debug, Clone)]
pub struct Machines {
    path: PathBuf,
    writing: Arc<Mutex<()>>,
}

impl Machines {
    pub fn new(path: PathBuf) -> Self {
        Self {
            path,
            writing: Arc::default(),
        }
    }

    pub fn list(&self) -> Result<Vec<MachineEntry>, NetError> {
        let failed = || NetError::Machines(self.path.clone());
        match std::fs::read_to_string(&self.path) {
            Ok(text) => Ok(toml::from_str::<MachinesFile>(&text)
                .or_raise(failed)?
                .machines),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(Vec::new()),
            Err(e) => Err(e).or_raise(failed),
        }
    }

    /// Whether the machine `id` is trusted. A list that cannot be read
    /// trusts nobody.
    pub fn allows(&self, id: MachineId) -> bool {
        self.find(id).is_some()
    }

    pub fn find(&self, id: MachineId) -> Option<MachineEntry> {
        self.list().ok()?.into_iter().find(|m| m.id == id)
    }

    /// Trust `entry`. It takes the place of what was known about the same
    /// machine; its name must not be another machine's.
    pub fn add(&self, entry: MachineEntry) -> Result<(), NetError> {
        if !Self::is_name(&entry.name) {
            bail!(NetError::InvalidName(entry.name));
        }
        let _writing = self.writing.lock().unwrap_or_else(|e| e.into_inner());
        let mut machines = self.list()?;
        machines.retain(|m| m.id != entry.id);
        if machines.iter().any(|m| m.name == entry.name) {
            bail!(NetError::NameTaken(entry.name));
        }
        machines.push(entry);
        self.write(machines)
    }

    /// Trust `entry` under its name, or under its name and the start of its
    /// id when another machine has that name.
    pub fn add_renaming(&self, mut entry: MachineEntry) -> Result<MachineEntry, NetError> {
        entry.name = Self::as_name(&entry.name);
        let taken = self
            .list()?
            .iter()
            .any(|m| m.name == entry.name && m.id != entry.id);
        if taken {
            let id = entry.id.to_string();
            entry.name = format!("{}-{}", entry.name, &id[..8]);
        }
        self.add(entry.clone())?;
        Ok(entry)
    }

    /// Stop trusting the machine called `name`.
    pub fn remove(&self, name: &str) -> Result<MachineEntry, NetError> {
        let _writing = self.writing.lock().unwrap_or_else(|e| e.into_inner());
        let mut machines = self.list()?;
        let Some(at) = machines.iter().position(|m| m.name == name) else {
            bail!(NetError::UnknownMachine(name.to_string()));
        };
        let removed = machines.remove(at);
        self.write(machines)?;
        Ok(removed)
    }

    /// Whether `name` can name a machine: it is typed in commands and is
    /// part of a URL.
    pub fn is_name(name: &str) -> bool {
        !name.is_empty() && name.chars().all(Self::is_name_char)
    }

    /// `text` as a machine's name, for a name this machine did not choose.
    fn as_name(text: &str) -> String {
        let name: String = text
            .chars()
            .map(|c| if Self::is_name_char(c) { c } else { '-' })
            .collect();
        if name.is_empty() {
            "machine".to_string()
        } else {
            name
        }
    }

    fn is_name_char(c: char) -> bool {
        c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.')
    }

    fn write(&self, machines: Vec<MachineEntry>) -> Result<(), NetError> {
        let failed = || NetError::Machines(self.path.clone());
        let text = toml::to_string(&MachinesFile { machines }).or_raise(failed)?;
        if let Some(dir) = self.path.parent() {
            std::fs::create_dir_all(dir).or_raise(failed)?;
        }
        std::fs::write(&self.path, text).or_raise(failed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Identity;

    fn machines() -> (tempfile::TempDir, Machines) {
        let dir = tempfile::tempdir().unwrap();
        let machines = Machines::new(dir.path().join("config/machines.toml"));
        (dir, machines)
    }

    fn entry(name: &str) -> MachineEntry {
        MachineEntry {
            name: name.to_string(),
            id: Identity::generate().id(),
            relay_url: Some("https://relay.example/".to_string()),
        }
    }

    #[test]
    fn nobody_is_trusted_before_anyone_is_added() {
        let (_dir, machines) = machines();

        assert_eq!(machines.list().unwrap(), Vec::new());
        assert!(!machines.allows(Identity::generate().id()));
    }

    #[test]
    fn an_added_machine_is_trusted_and_listed() {
        let (_dir, machines) = machines();
        let devbox = entry("devbox");

        machines.add(devbox.clone()).unwrap();

        assert!(machines.allows(devbox.id));
        assert_eq!(machines.list().unwrap(), vec![devbox]);
    }

    #[test]
    fn a_name_belongs_to_one_machine() {
        let (_dir, machines) = machines();
        machines.add(entry("devbox")).unwrap();

        let error = machines.add(entry("devbox")).unwrap_err();

        assert!(matches!(&*error, NetError::NameTaken(name) if name == "devbox"));
    }

    #[test]
    fn adding_a_known_machine_again_renames_it() {
        let (_dir, machines) = machines();
        let devbox = entry("devbox");
        machines.add(devbox.clone()).unwrap();

        machines
            .add(MachineEntry {
                name: "dev1".to_string(),
                ..devbox.clone()
            })
            .unwrap();

        let listed = machines.list().unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].name, "dev1");
    }

    #[test]
    fn a_taken_name_gets_the_start_of_the_id() {
        let (_dir, machines) = machines();
        machines.add(entry("laptop")).unwrap();
        let other = entry("laptop");

        let added = machines.add_renaming(other.clone()).unwrap();

        assert_eq!(added.name, format!("laptop-{}", &other.id.to_string()[..8]));
        assert!(machines.allows(other.id));
    }

    #[test]
    fn a_name_is_something_to_type() {
        let (_dir, machines) = machines();

        for name in ["", "dev box", "dev/box"] {
            let error = machines.add(entry(name)).unwrap_err();
            assert!(matches!(&*error, NetError::InvalidName(_)), "{name:?}");
        }
        machines.add(entry("dev-box_1.local")).unwrap();
    }

    #[test]
    fn a_name_another_machine_chose_is_made_typable() {
        let (_dir, machines) = machines();

        let added = machines.add_renaming(entry("Tom's MacBook")).unwrap();

        assert_eq!(added.name, "Tom-s-MacBook");
    }

    #[test]
    fn a_removed_machine_is_not_trusted() {
        let (_dir, machines) = machines();
        let devbox = entry("devbox");
        machines.add(devbox.clone()).unwrap();

        machines.remove("devbox").unwrap();

        assert!(!machines.allows(devbox.id));
        let error = machines.remove("devbox").unwrap_err();
        assert!(matches!(&*error, NetError::UnknownMachine(_)));
    }

    #[test]
    fn a_damaged_file_trusts_nobody_and_is_an_error_to_list() {
        let (_dir, machines) = machines();
        let devbox = entry("devbox");
        machines.add(devbox.clone()).unwrap();
        std::fs::write(&machines.path, "machine = 3").unwrap();

        assert!(!machines.allows(devbox.id));
        assert!(machines.list().is_err());
    }
}
