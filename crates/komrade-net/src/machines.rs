use crate::{MachineId, NetError};
use exn::{Result, ResultExt, bail};
use serde::{Deserialize, Serialize};
use std::io::ErrorKind;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::SystemTime;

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

/// What tells one content of the file from the next without reading it.
///
/// Where the system keeps them, this includes which file it is and when it
/// was last changed in any way, so a copy that keeps the time it was
/// modified still counts as another file.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Stamp {
    modified: SystemTime,
    len: u64,
    #[cfg(unix)]
    inode: u64,
    #[cfg(unix)]
    changed: (i64, i64),
}

impl Stamp {
    fn of(file: &std::fs::Metadata) -> std::io::Result<Self> {
        #[cfg(unix)]
        use std::os::unix::fs::MetadataExt;

        Ok(Self {
            modified: file.modified()?,
            len: file.len(),
            #[cfg(unix)]
            inode: file.ino(),
            #[cfg(unix)]
            changed: (file.ctime(), file.ctime_nsec()),
        })
    }
}

/// The file as it was read last.
#[derive(Debug)]
struct Read {
    stamp: Stamp,
    machines: Vec<MachineEntry>,
}

/// The machines a daemon trusts, kept in one file. Every question looks at
/// the file and reads it again when it changed, so an edit by hand counts
/// at once.
#[derive(Debug, Clone)]
pub struct Machines {
    path: PathBuf,
    writing: Arc<Mutex<()>>,
    read: Arc<Mutex<Option<Read>>>,
}

impl Machines {
    pub fn new(path: PathBuf) -> Self {
        Self {
            path,
            writing: Arc::default(),
            read: Arc::default(),
        }
    }

    pub fn list(&self) -> Result<Vec<MachineEntry>, NetError> {
        self.ask(<[MachineEntry]>::to_vec)
    }

    /// Whether the machine `id` is trusted. A list that cannot be read
    /// trusts nobody.
    pub fn allows(&self, id: MachineId) -> bool {
        self.ask(|machines| machines.iter().any(|m| m.id == id))
            .unwrap_or(false)
    }

    pub fn find(&self, id: MachineId) -> Option<MachineEntry> {
        self.ask(|machines| machines.iter().find(|m| m.id == id).cloned())
            .ok()
            .flatten()
    }

    /// Ask `question` of the machines in the file as it is now.
    fn ask<T>(&self, question: impl FnOnce(&[MachineEntry]) -> T) -> Result<T, NetError> {
        let failed = || NetError::Machines(self.path.clone());
        let stamp = match std::fs::metadata(&self.path) {
            Ok(file) => Stamp::of(&file).or_raise(failed)?,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(question(&[])),
            Err(e) => return Err(e).or_raise(failed),
        };
        let mut read = self.read();
        if let Some(read) = read.as_ref().filter(|read| read.stamp == stamp) {
            return Ok(question(&read.machines));
        }
        *read = None;
        let machines = match std::fs::read_to_string(&self.path) {
            Ok(text) => {
                toml::from_str::<MachinesFile>(&text)
                    .or_raise(failed)?
                    .machines
            }
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(question(&[])),
            Err(e) => return Err(e).or_raise(failed),
        };
        let answer = question(&machines);
        *read = Some(Read { stamp, machines });
        Ok(answer)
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

    /// Trust `entry` under the name it gives itself, or under that name and
    /// the start of its id when another machine has it. A machine that is
    /// known already keeps the name it has here.
    pub fn add_renaming(&self, mut entry: MachineEntry) -> Result<MachineEntry, NetError> {
        let machines = self.list()?;
        if let Some(known) = machines.iter().find(|m| m.id == entry.id) {
            entry.name = known.name.clone();
        } else {
            entry.name = Self::as_name(&entry.name);
            if machines.iter().any(|m| m.name == entry.name) {
                let id = entry.id.to_string();
                entry.name = format!("{}-{}", entry.name, &id[..8]);
            }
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
    /// one segment of a URL, so it starts with a letter or a digit (`.` and
    /// `..` mean something else there).
    pub fn is_name(name: &str) -> bool {
        name.starts_with(|c: char| c.is_ascii_alphanumeric())
            && name.chars().all(Self::is_name_char)
    }

    /// `text` as a machine's name, for a name this machine did not choose.
    fn as_name(text: &str) -> String {
        let name: String = text
            .chars()
            .map(|c| if Self::is_name_char(c) { c } else { '-' })
            .collect();
        let name = name.trim_start_matches(|c: char| !c.is_ascii_alphanumeric());
        if name.is_empty() {
            "machine".to_string()
        } else {
            name.to_string()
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
        // Renamed into place, so nobody ever reads half a list and a crash
        // leaves the list that was there. Where the file is a link, the
        // file it points at is the one replaced. Where nothing can be
        // written beside it, the file itself is written.
        let file = std::fs::canonicalize(&self.path).unwrap_or_else(|_| self.path.clone());
        let unfinished = file.with_extension("toml.tmp");
        match std::fs::write(&unfinished, &text) {
            Ok(()) => std::fs::rename(&unfinished, &file).or_raise(failed)?,
            Err(_) => std::fs::write(&file, &text).or_raise(failed)?,
        }
        *self.read() = None;
        Ok(())
    }

    fn read(&self) -> MutexGuard<'_, Option<Read>> {
        self.read.lock().unwrap_or_else(|e| e.into_inner())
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

        for name in ["", "dev box", "dev/box", ".", "..", "-dev", ".dev"] {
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
    fn a_name_of_dots_becomes_one_that_can_be_typed() {
        let (_dir, machines) = machines();

        let dots = machines.add_renaming(entry("..")).unwrap();
        let hidden = machines.add_renaming(entry(".local")).unwrap();

        assert_eq!(dots.name, "machine");
        assert_eq!(hidden.name, "local");
    }

    #[test]
    fn a_known_machine_keeps_the_name_it_was_given() {
        let (_dir, machines) = machines();
        let devbox = entry("dev1");
        machines.add(devbox.clone()).unwrap();

        let added = machines
            .add_renaming(MachineEntry {
                name: "devbox".to_string(),
                relay_url: Some("https://other.example/".to_string()),
                ..devbox.clone()
            })
            .unwrap();

        assert_eq!(added.name, "dev1");
        let listed = machines.list().unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].name, "dev1");
        assert_eq!(
            listed[0].relay_url.as_deref(),
            Some("https://other.example/")
        );
    }

    #[test]
    fn an_edit_by_hand_counts_at_once() {
        let (_dir, machines) = machines();
        let devbox = entry("devbox");
        machines.add(devbox.clone()).unwrap();
        assert!(machines.allows(devbox.id));

        std::fs::write(&machines.path, "").unwrap();

        assert!(!machines.allows(devbox.id));
    }

    #[cfg(unix)]
    #[test]
    fn an_edit_that_keeps_length_and_time_still_counts() {
        let (_dir, machines) = machines();
        let devbox = entry("devbox");
        machines.add(devbox.clone()).unwrap();
        assert!(machines.allows(devbox.id));
        let modified = std::fs::metadata(&machines.path)
            .unwrap()
            .modified()
            .unwrap();
        let other = Identity::generate().id();
        let edited = std::fs::read_to_string(&machines.path)
            .unwrap()
            .replace(&devbox.id.to_string(), &other.to_string());
        // Some systems tell changes apart only a few milliseconds apart.
        std::thread::sleep(std::time::Duration::from_millis(50));

        std::fs::write(&machines.path, edited).unwrap();
        std::fs::File::options()
            .write(true)
            .open(&machines.path)
            .unwrap()
            .set_modified(modified)
            .unwrap();

        assert!(!machines.allows(devbox.id));
        assert!(machines.allows(other));
    }

    #[cfg(unix)]
    #[test]
    fn a_linked_list_stays_a_link() {
        let (dir, machines) = machines();
        let kept = dir.path().join("dotfiles/machines.toml");
        std::fs::create_dir_all(kept.parent().unwrap()).unwrap();
        std::fs::create_dir_all(machines.path.parent().unwrap()).unwrap();
        std::fs::write(&kept, "").unwrap();
        std::os::unix::fs::symlink(&kept, &machines.path).unwrap();
        let devbox = entry("devbox");

        machines.add(devbox.clone()).unwrap();

        assert!(machines.path.symlink_metadata().unwrap().is_symlink());
        assert!(std::fs::read_to_string(&kept).unwrap().contains("devbox"));
        assert!(machines.allows(devbox.id));
    }

    #[cfg(unix)]
    #[test]
    fn a_list_in_a_directory_that_cannot_be_written_is_written_itself() {
        use std::os::unix::fs::PermissionsExt;
        let (_dir, machines) = machines();
        machines.add(entry("laptop")).unwrap();
        let config = machines.path.parent().unwrap().to_path_buf();
        std::fs::set_permissions(&config, std::fs::Permissions::from_mode(0o555)).unwrap();
        let devbox = entry("devbox");

        let added = machines.add(devbox.clone());

        std::fs::set_permissions(&config, std::fs::Permissions::from_mode(0o755)).unwrap();
        added.unwrap();
        assert!(machines.allows(devbox.id));
    }

    #[test]
    fn nothing_is_left_beside_the_list_after_writing_it() {
        let (dir, machines) = machines();
        machines.add(entry("devbox")).unwrap();

        let files: Vec<_> = std::fs::read_dir(dir.path().join("config"))
            .unwrap()
            .map(|file| file.unwrap().file_name())
            .collect();

        assert_eq!(files, ["machines.toml"]);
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
