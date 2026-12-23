use komrade_kernel::MachineName;

use crate::name::MachineNameExt;
use crate::{MachineId, NetError};
use exn::{Result, ResultExt, bail};
use serde::{Deserialize, Serialize};
use std::io::ErrorKind;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::SystemTime;
use tokio::sync::watch;

/// A machine this daemon knows: one it reaches, one that may connect here,
/// or both. Which, depends on who added whom: adding a machine lets the
/// one that adds reach the one that is added, and not the other way.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MachineEntry {
    pub name: MachineName,
    pub id: MachineId,
    /// The relay the machine listens on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub relay_url: Option<String>,
    /// This machine added it: it lets this machine in.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub outbound: bool,
    /// It added this machine: it may connect here.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub inbound: bool,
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
    changes: Arc<watch::Sender<()>>,
}

impl Machines {
    pub fn new(path: PathBuf) -> Self {
        Self {
            path,
            writing: Arc::default(),
            read: Arc::default(),
            changes: Arc::default(),
        }
    }

    /// Tells of each change of the machines from now on. An edit by hand is
    /// told once somebody asks for the machines after it.
    pub fn changes(&self) -> watch::Receiver<()> {
        self.changes.subscribe()
    }

    pub fn list(&self) -> Result<Vec<MachineEntry>, NetError> {
        self.ask(<[MachineEntry]>::to_vec)
    }

    /// Whether the machine `id` may connect here. A list that cannot be
    /// read lets nobody in.
    pub fn allows(&self, id: MachineId) -> bool {
        self.ask(|machines| machines.iter().any(|m| m.id == id && m.inbound))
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
        if let Some(read) = self.read().as_ref().filter(|read| read.stamp == stamp) {
            return Ok(question(&read.machines));
        }
        // Read without holding up the others who ask.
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
        let before = self.read().replace(Read { stamp, machines });
        if before.is_some() {
            self.changes.send_replace(());
        }
        Ok(answer)
    }

    /// Know `entry`. It takes the place of what was known about the same
    /// machine; its name must not be another machine's.
    pub fn add(&self, entry: MachineEntry) -> Result<(), NetError> {
        self.change(|machines| Self::put(machines, entry))
    }

    /// Let in the machine `id`, which calls itself `reported`: under the
    /// name closest to that, or under that name and the start of its id
    /// when another machine has it. A machine that is known already keeps
    /// the name it has here, and whether this machine reaches it.
    pub fn add_reported(
        &self,
        reported: &str,
        id: MachineId,
        relay_url: Option<String>,
    ) -> Result<MachineEntry, NetError> {
        self.change(|machines| {
            let known = machines.iter().find(|m| m.id == id);
            let outbound = known.is_some_and(|known| known.outbound);
            let name = match known {
                Some(known) => known.name.clone(),
                None => {
                    let name = MachineName::closest_to(reported);
                    match machines.iter().any(|m| m.name == name) {
                        true => name.of(id),
                        false => name,
                    }
                }
            };
            let entry = MachineEntry {
                name,
                id,
                relay_url,
                outbound,
                inbound: true,
            };
            Self::put(machines, entry.clone())?;
            Ok(entry)
        })
    }

    /// Stop trusting the machine called `name`.
    pub fn remove(&self, name: &str) -> Result<MachineEntry, NetError> {
        self.change(|machines| {
            let Some(at) = machines.iter().position(|m| m.name == name) else {
                bail!(NetError::UnknownMachine(name.to_string()));
            };
            Ok(machines.remove(at))
        })
    }

    /// Change the machines in the file, one change at a time, so nothing
    /// that a change decides on is changed under it.
    fn change<T>(
        &self,
        change: impl FnOnce(&mut Vec<MachineEntry>) -> Result<T, NetError>,
    ) -> Result<T, NetError> {
        let _writing = self.writing.lock().unwrap_or_else(|e| e.into_inner());
        let mut machines = self.list()?;
        let changed = change(&mut machines)?;
        self.write(machines)?;
        Ok(changed)
    }

    fn put(machines: &mut Vec<MachineEntry>, entry: MachineEntry) -> Result<(), NetError> {
        machines.retain(|m| m.id != entry.id);
        if machines.iter().any(|m| m.name == entry.name) {
            bail!(NetError::NameTaken(entry.name.into()));
        }
        machines.push(entry);
        Ok(())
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
        self.changes.send_replace(());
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
            name: name.parse().unwrap(),
            id: Identity::generate().id(),
            relay_url: Some("https://relay.example/".to_string()),
            outbound: false,
            inbound: true,
        }
    }

    #[test]
    fn a_machine_this_one_only_reaches_may_not_connect_here() {
        let (_dir, machines) = machines();
        let devbox = MachineEntry {
            outbound: true,
            inbound: false,
            ..entry("devbox")
        };

        machines.add(devbox.clone()).unwrap();

        assert!(!machines.allows(devbox.id));
        assert_eq!(machines.list().unwrap(), vec![devbox]);
    }

    #[test]
    fn a_machine_that_is_reached_keeps_being_reached_when_it_is_let_in() {
        let (_dir, machines) = machines();
        let devbox = MachineEntry {
            outbound: true,
            inbound: false,
            ..entry("dev1")
        };
        machines.add(devbox.clone()).unwrap();

        let added = machines.add_reported("devbox", devbox.id, None).unwrap();

        assert!(added.outbound && added.inbound);
        assert_eq!(added.name, "dev1");
        assert!(machines.allows(devbox.id));
    }

    #[test]
    fn a_machine_in_a_file_may_not_connect_unless_the_file_says_so() {
        let (_dir, machines) = machines();
        let id = Identity::generate().id();
        std::fs::create_dir_all(machines.path.parent().unwrap()).unwrap();
        std::fs::write(
            &machines.path,
            format!("[[machine]]\nname = \"devbox\"\nid = \"{id}\"\n"),
        )
        .unwrap();

        assert!(!machines.allows(id));
        assert_eq!(machines.list().unwrap().len(), 1);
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
                name: "dev1".parse().unwrap(),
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

        let added = machines
            .add_reported("laptop", other.id, other.relay_url.clone())
            .unwrap();

        assert_eq!(
            added.name.as_str(),
            format!("laptop-{}", &other.id.to_string()[..8])
        );
        assert!(machines.allows(other.id));
    }

    #[test]
    fn a_known_machine_keeps_the_name_it_was_given() {
        let (_dir, machines) = machines();
        let devbox = entry("dev1");
        machines.add(devbox.clone()).unwrap();

        let added = machines
            .add_reported(
                "devbox",
                devbox.id,
                Some("https://other.example/".to_string()),
            )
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

    #[test]
    fn whoever_waits_is_told_of_each_change_and_of_an_edit_once_somebody_asks() {
        let (_dir, machines) = machines();
        let mut changes = machines.changes();

        machines.add(entry("devbox")).unwrap();
        assert!(changes.has_changed().unwrap());
        changes.mark_unchanged();

        machines.list().unwrap();
        machines.list().unwrap();
        assert!(!changes.has_changed().unwrap());

        std::fs::write(&machines.path, "").unwrap();
        machines.list().unwrap();
        assert!(changes.has_changed().unwrap());
        changes.mark_unchanged();

        machines.add(entry("laptop")).unwrap();
        machines.remove("laptop").unwrap();
        assert!(changes.has_changed().unwrap());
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
    fn a_name_that_is_none_makes_the_whole_file_damaged() {
        let (_dir, machines) = machines();
        let devbox = entry("devbox");
        machines.add(devbox.clone()).unwrap();
        let edited = std::fs::read_to_string(&machines.path)
            .unwrap()
            .replace("\"devbox\"", "\"dev box\"");
        std::fs::write(&machines.path, edited).unwrap();

        assert!(!machines.allows(devbox.id));
        assert!(machines.list().is_err());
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
