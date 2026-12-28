//! Who can be written to now, and whom a typed address means.

use std::collections::{BTreeMap, BTreeSet};

use chrono::{DateTime, Utc};
use komrade_kernel::{
    Address, FolderName, KomradeName, ProjectName, SessionAddress, SessionId, SessionName,
    WorkspaceAddress, WorkspaceName,
};

use crate::mailbox::{Entry, Mailbox, Wants};
use crate::message::{Holder, Reader, Writer};
use crate::requests::{Actor, Reaches};

/// Every address that this daemon knows now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AddressBook {
    pub me: KomradeName,
    pub projects: Vec<KnownProject>,
    /// The sessions that are there and have no address now, those of a project that was removed among them. Each reads its
    /// mail once it has one again.
    pub without_address: BTreeSet<SessionId>,
    /// The sessions whose record cannot be read, so that nothing is known of them but that they did not end.
    pub not_read: BTreeSet<SessionId>,
    /// The main session of each workspace that has one, which reads the mail to the workspace. It is known also while the
    /// workspaces of a project are not.
    pub mains: BTreeMap<WorkspaceAddress, SessionId>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KnownProject {
    pub name: ProjectName,
    pub aliases: BTreeSet<ProjectName>,
    pub workspaces: KnownWorkspaces,
}

/// The workspaces of a project.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KnownWorkspaces {
    Read(Vec<KnownWorkspace>),
    /// Which there are is not known now.
    NotRead {
        reason: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KnownWorkspace {
    pub address: WorkspaceAddress,
    pub placed: Placed,
    pub stands: Stands,
    /// Its sessions that have an address, each by the name it has now.
    pub sessions: BTreeMap<SessionName, SessionId>,
}

/// When a workspace was placed, which tells it from another one that had its address before.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Placed {
    At(DateTime<Utc>),
    /// It was kept before its record said so.
    NotSaid,
    /// Its record cannot be read, so which one it is is not known now.
    NotRead {
        reason: String,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stands {
    Living,
    Ended(Ended),
}

/// How a workspace ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ended {
    Archived,
    Removed,
}

impl std::fmt::Display for Ended {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Archived => "archived",
            Self::Removed => "removed",
        })
    }
}

/// Whose mail somebody reads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Reads {
    /// Their own first, and then that of the workspace whose main session they are.
    pub(crate) holders: Vec<Holder>,
    /// Why it is not known whose mail they read next to their own.
    pub(crate) not_known: Option<String>,
}

/// Whether a session gets its mail.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SessionStands {
    AtAnAddress,
    /// It is there, and reads nothing until it has an address again.
    WithoutAddress,
    Ended,
    NotKnown,
}

/// Why a typed address means nobody that mail can be sent to.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum FindAddressError {
    /// `nearest` are those that may be meant.
    #[error(
        "mail cannot be sent to `{address}`{}",
        listed(". There is: ", nearest)
    )]
    Unknown {
        address: String,
        nearest: Vec<Address>,
    },
    #[error("`{address}` can mean several{}", listed(": ", matches))]
    Ambiguous {
        address: String,
        matches: Vec<Address>,
    },
    #[error("whether `{address}` exists is not known now: {reason}")]
    NotKnownNow { address: String, reason: String },
    #[error("the workspace `{workspace}` was {how}, so nobody reads mail there")]
    WorkspaceGone {
        workspace: WorkspaceAddress,
        how: Ended,
    },
}

fn listed(before: &str, addresses: &[Address]) -> String {
    if addresses.is_empty() {
        return String::new();
    }
    let each: Vec<_> = addresses.iter().map(|it| format!("`{it}`")).collect();
    format!("{before}{}", each.join(", "))
}

/// Why it is not known who can be written to.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("which addresses there are is not known now: {reason}")]
pub struct AddressesError {
    pub reason: String,
}

/// Who can be written to, which other features know.
pub trait Addresses: Send + Sync {
    /// The addresses as they are now.
    ///
    /// # Errors
    ///
    /// [`AddressesError`] when not even the projects are known. One whose workspaces are not known says so itself.
    fn now(&self) -> impl Future<Output = Result<AddressBook, AddressesError>> + Send;
}

/// As many addresses as a refusal names.
const NEAREST: usize = 5;

/// What was typed, as far as its form says it.
enum Typed<'a> {
    Name(&'a str),
    /// A workspace, or with a session one in it.
    In(Option<SessionName>, Where<'a>),
}

/// The workspace of a typed address.
enum Where<'a> {
    /// `.`: the one I am in.
    Here,
    /// `main`, which is looked for.
    Called(&'a str),
    /// `kp/0.19/main`
    At(&'a str),
}

impl<'a> Typed<'a> {
    /// `None` when it has no form of an address.
    fn read(typed: &'a str) -> Option<Self> {
        let place = |text: &'a str| match text {
            "." => Where::Here,
            text if text.contains('/') => Where::At(text),
            text => Where::Called(text),
        };
        match typed.split_once('@') {
            Some((session, workspace)) => {
                let session = SessionName::new(session).ok()?;
                Some(Self::In(Some(session), place(workspace)))
            }
            None => Some(match place(typed) {
                Where::Called(name) => Self::Name(name),
                place => Self::In(None, place),
            }),
        }
    }
}

/// Where an address points.
enum Place<'a> {
    Me,
    In {
        workspace: &'a KnownWorkspace,
        session: Option<SessionName>,
    },
}

impl AddressBook {
    /// Whom `typed` means: a full address, or a short form for someone in the workspace `near`.
    ///
    /// # Errors
    ///
    /// [`FindAddressError`] says why it means nobody that can be written to.
    pub fn find(
        &self,
        typed: &str,
        near: Option<&WorkspaceAddress>,
    ) -> Result<Address, FindAddressError> {
        let (found, session) = match self.place(typed, near)? {
            Place::Me => return Ok(self.my_address()),
            Place::In { workspace, session } => (workspace, session),
        };
        match session {
            None => Ok(Address::Workspace {
                workspace: found.address.clone(),
            }),
            Some(session) if found.sessions.contains_key(&session) => Ok(at(found, &session)),
            Some(_) => Err(FindAddressError::Unknown {
                address: typed.to_owned(),
                nearest: sessions_of(found).take(NEAREST).collect(),
            }),
        }
    }

    /// Where `typed` points: at me, or in a workspace that did not end.
    fn place(
        &self,
        typed: &str,
        near: Option<&WorkspaceAddress>,
    ) -> Result<Place<'_>, FindAddressError> {
        let unknown = |nearest: Vec<Address>| FindAddressError::Unknown {
            address: typed.to_owned(),
            nearest,
        };
        let (session, workspace) = match Typed::read(typed) {
            None => return Err(unknown(Vec::new())),
            Some(Typed::Name(name)) if self.me == *name => return Ok(Place::Me),
            Some(Typed::Name(name)) => return Err(unknown(self.sessions_called(name))),
            Some(Typed::In(session, workspace)) => (session, workspace),
        };
        let found = match workspace {
            Where::Here => {
                let near = near.ok_or_else(|| unknown(Vec::new()))?;
                self.workspace_at(typed, near, session.as_ref())?
            }
            Where::At(path) => {
                let address: WorkspaceAddress = path.parse().map_err(|_| unknown(Vec::new()))?;
                self.workspace_at(typed, &address, session.as_ref())?
            }
            Where::Called(name) => {
                let name = WorkspaceName::new(name).map_err(|_| unknown(Vec::new()))?;
                self.workspace_called(typed, &name, near, session.as_ref())?
            }
        };
        if let Stands::Ended(how) = found.stands {
            return Err(FindAddressError::WorkspaceGone {
                workspace: found.address.clone(),
                how,
            });
        }
        Ok(Place::In {
            workspace: found,
            session,
        })
    }

    /// Who has `address` now, when somebody does.
    pub fn holder_at(&self, address: &Address) -> Option<Holder> {
        match address {
            Address::Name { name } => (*name == self.me).then_some(Holder::Me),
            Address::Workspace { workspace } => self.living_at(workspace)?.holder().ok(),
            Address::Session { session, workspace } => {
                let id = self.living_at(workspace)?.sessions.get(session)?.clone();
                Some(Holder::Session { id })
            }
        }
    }

    /// What `holder` is called now: nothing when it is a session or a workspace that ended, or a session of one.
    pub fn address_of(&self, holder: &Holder) -> Option<Address> {
        match holder {
            Holder::Me => Some(self.my_address()),
            Holder::Session { id } => self.session(id).map(Address::from),
            Holder::Workspace { address, .. } => {
                let found = self.living_at(address)?;
                let is_it = found.holder().is_ok_and(|it| it == *holder);
                is_it.then(|| found.address())
            }
        }
    }

    /// The address that the session `id` has now.
    fn session(&self, id: &SessionId) -> Option<SessionAddress> {
        let mut all = self.projects.iter().flat_map(living);
        all.find_map(|workspace| {
            let mut sessions = workspace.sessions.iter();
            let (name, _) = sessions.find(|(_, it)| *it == id)?;
            Some(SessionAddress {
                session: name.clone(),
                workspace: workspace.address.clone(),
            })
        })
    }

    fn living_at(&self, address: &WorkspaceAddress) -> Option<&KnownWorkspace> {
        let mut all = self.projects.iter().flat_map(living);
        all.find(|it| it.address == *address)
    }

    /// Whose mail `writer` reads.
    pub(crate) fn read_by(&self, writer: &Writer) -> Reads {
        let mut reads = Reads {
            holders: vec![Holder::from(writer)],
            not_known: None,
        };
        let Writer::Session { id } = writer else {
            return reads;
        };
        for (address, _) in self.mains.iter().filter(|(_, main)| *main == id) {
            let project = self.project(&address.project);
            match project.map(|it| &it.workspaces) {
                Some(KnownWorkspaces::Read(_)) => {}
                Some(KnownWorkspaces::NotRead { reason }) => {
                    reads.not_known = Some(not_read(&address.project, reason));
                }
                // An adopted clone and what runs in it stay when their project is removed.
                None => {
                    let project = &address.project;
                    reads.not_known = Some(format!("there is no project `{project}` now"));
                }
            }
            match self.living_at(address).map(KnownWorkspace::holder) {
                Some(Ok(holder)) => reads.holders.push(holder),
                Some(Err(reason)) => reads.not_known = Some(reason),
                None => {}
            }
        }
        reads
    }

    /// The workspace that `actor` is in, when no main session is known there.
    ///
    /// # Errors
    ///
    /// Why it is not known which workspace that is.
    pub(crate) fn without_main(&self, actor: &Actor) -> Result<Option<Holder>, String> {
        let Actor::Session { id, address } = actor else {
            return Ok(None);
        };
        // Its session proves where it is, also while the workspaces of the project are not read.
        let address = self.session(id).or_else(|| address.clone());
        let address = address.map(|it| it.workspace);
        let Some(address) = address.filter(|it| !self.mains.contains_key(it)) else {
            return Ok(None);
        };
        if let Some(KnownWorkspaces::NotRead { reason }) =
            self.project(&address.project).map(|it| &it.workspaces)
        {
            return Err(not_read(&address.project, reason));
        }
        let workspace = self.living_at(&address);
        workspace.map(KnownWorkspace::holder).transpose()
    }

    /// Which messages are there for `writer`.
    pub(crate) fn reader(&self, writer: &Writer) -> Reader {
        match writer {
            Writer::Me => Reader::Everything,
            Writer::Session { .. } => Reader::These(self.read_by(writer).holders),
        }
    }

    /// Who reads mail to the workspace `holder`, which was called `address`.
    pub(crate) fn reaches_in(&self, holder: &Holder, address: &WorkspaceAddress) -> Reaches {
        if self.address_of(holder).is_none() {
            let project = self.project(&address.project).map(|it| &it.workspaces);
            let found = self.living_at(address).map(KnownWorkspace::holder);
            return match (project, found) {
                (Some(KnownWorkspaces::Read(_)), None | Some(Ok(_))) => Reaches::WorkspaceEnded,
                _ => Reaches::NotKnown,
            };
        }
        match self.mains.get(address) {
            None => Reaches::NobodyYet,
            Some(main) => (self.session(main)).map_or(Reaches::NotKnown, Reaches::Session),
        }
    }

    /// What `holder` is called now, or else the address that they had `last`: when their session is there and has none
    /// now, wherever it is, and when it ended in a workspace that is there.
    ///
    /// # Errors
    ///
    /// [`FindAddressError`] when nobody reads mail there any more, or when that is not known.
    pub(crate) fn last_of(
        &self,
        holder: &Holder,
        last: &Address,
    ) -> Result<Address, FindAddressError> {
        if let Some(address) = self.address_of(holder) {
            return Ok(address);
        }
        if let Holder::Session { id } = holder
            && self.without_address.contains(id)
        {
            return Ok(last.clone());
        }
        let place = self.place(&last.to_string(), None)?;
        match (holder, place) {
            (Holder::Workspace { .. }, Place::In { workspace, .. }) => {
                workspace.known_as(&last.to_string())?;
                // Another one has its address.
                Err(FindAddressError::Unknown {
                    address: last.to_string(),
                    nearest: Vec::new(),
                })
            }
            _ => Ok(last.clone()),
        }
    }

    /// How the session `id` stands, which was called `last`.
    pub(crate) fn standing_of(&self, id: &SessionId, last: &SessionAddress) -> SessionStands {
        let holder = Holder::Session { id: id.clone() };
        if self.address_of(&holder).is_some() {
            return SessionStands::AtAnAddress;
        }
        if self.without_address.contains(id) {
            return SessionStands::WithoutAddress;
        }
        if self.not_read.contains(id) {
            return SessionStands::NotKnown;
        }
        // It ended for certain only when the workspace that it was in is known.
        match self.place(&last.to_string(), None) {
            Ok(_) => SessionStands::Ended,
            Err(_) => SessionStands::NotKnown,
        }
    }

    /// The address that `typed` writes in full, by the name of its project and not by an alias, whether there is
    /// anybody or not: that of a session that ended still has its mail.
    pub fn in_full(&self, typed: &str) -> Option<Address> {
        let address: Address = typed.parse().ok()?;
        Some(match address {
            Address::Name { .. } => address,
            Address::Workspace { workspace } => Address::Workspace {
                workspace: self.by_name_of_project(workspace),
            },
            Address::Session { session, workspace } => Address::Session {
                session,
                workspace: self.by_name_of_project(workspace),
            },
        })
    }

    /// Whose mail is sent to `typed`, and what they are called.
    ///
    /// # Errors
    ///
    /// [`FindAddressError`] says why it means nobody that can be written to.
    pub(crate) fn recipient(
        &self,
        typed: &str,
        near: Option<&WorkspaceAddress>,
    ) -> Result<(Holder, Address), FindAddressError> {
        let address = self.find(typed, near)?;
        if let Address::Workspace { workspace } = &address
            && let Some(found) = self.living_at(workspace)
        {
            return Ok((found.known_as(typed)?, address));
        }
        match self.holder_at(&address) {
            Some(holder) => Ok((holder, address)),
            None => Err(FindAddressError::Unknown {
                address: typed.to_owned(),
                nearest: Vec::new(),
            }),
        }
    }

    pub fn my_address(&self) -> Address {
        Address::Name {
            name: self.me.clone(),
        }
    }

    /// Whether somebody waits for the recipient of `entry` to do something. A session that ended waits for no answer, and
    /// what it wanted done is still to do.
    pub(crate) fn waits(&self, entry: &Entry) -> bool {
        match entry.wants {
            Wants::AnAnswer => !self.is_gone(&entry.by, &entry.from),
            Wants::Action | Wants::Nothing => entry.waits(),
        }
    }

    /// Has the next main session of a workspace be handed the questions that one before read and did not answer before it
    /// ended. Of one that goes on nothing comes again, and nothing of a workspace that ended, which nobody reads.
    pub(crate) fn hand_on(&self, mailbox: &mut Mailbox) {
        let holder = mailbox.holder();
        if !matches!(holder, Holder::Workspace { .. }) || self.address_of(holder).is_none() {
            return;
        }
        mailbox.hand_on(|question, reader| self.has_ended(reader) && self.waits(question));
    }

    /// Whether `reader` is a session that ended. The one that read the mail of a workspace is among those of it, while it
    /// is there.
    fn has_ended(&self, reader: &Writer) -> bool {
        match reader {
            Writer::Me => false,
            Writer::Session { id } => {
                self.session(id).is_none()
                    && !self.without_address.contains(id)
                    && !self.not_read.contains(id)
            }
        }
    }

    /// Whether whoever wrote something, as `from` then, never reads an answer: their session ended, or the workspace that
    /// it is in did.
    pub(crate) fn is_gone(&self, by: &Writer, from: &Address) -> bool {
        let (Writer::Session { id }, Address::Session { workspace, .. }) = (by, from) else {
            return false;
        };
        if self.session(id).is_some() || self.without_address.contains(id) {
            return false;
        }
        let may_be_there = self.not_read.contains(id);
        match self.project(&workspace.project).map(|it| &it.workspaces) {
            // A session of it is nowhere in this book while it goes on.
            Some(KnownWorkspaces::NotRead { .. }) => false,
            Some(KnownWorkspaces::Read(_)) => {
                let workspace = self.by_name_of_project(workspace.clone());
                !may_be_there || self.living_at(&workspace).is_none()
            }
            None => !may_be_there,
        }
    }

    fn project(&self, called: &ProjectName) -> Option<&KnownProject> {
        self.projects
            .iter()
            .find(|project| project.name == *called || project.aliases.contains(called))
    }

    fn by_name_of_project(&self, workspace: WorkspaceAddress) -> WorkspaceAddress {
        let project = match self.project(&workspace.project) {
            Some(project) => project.name.clone(),
            None => workspace.project,
        };
        WorkspaceAddress {
            project,
            ..workspace
        }
    }

    fn workspace_at(
        &self,
        typed: &str,
        address: &WorkspaceAddress,
        session: Option<&SessionName>,
    ) -> Result<&KnownWorkspace, FindAddressError> {
        let address = self.by_name_of_project(address.clone());
        let Some(project) = self.project(&address.project) else {
            return Err(FindAddressError::Unknown {
                address: typed.to_owned(),
                nearest: Vec::new(),
            });
        };
        let workspaces = read(typed, project)?;
        let found = workspaces.iter().find(|it| it.address == address);
        found.ok_or_else(|| FindAddressError::Unknown {
            address: typed.to_owned(),
            nearest: nearest(workspaces, &address.name, session),
        })
    }

    /// The one workspace that is called `name`: next to `near`, else in its project, and with no `near` in all of them.
    fn workspace_called(
        &self,
        typed: &str,
        name: &WorkspaceName,
        near: Option<&WorkspaceAddress>,
        session: Option<&SessionName>,
    ) -> Result<&KnownWorkspace, FindAddressError> {
        let projects: Vec<_> = match near {
            Some(near) => self.project(&near.project).into_iter().collect(),
            None => self.projects.iter().collect(),
        };
        // One that was not read may have the workspace that is meant, or another one of that name.
        let mut all = Vec::new();
        for project in projects {
            all.extend(read(typed, project)?);
        }
        let folder: Option<&[FolderName]> = near.map(|near| near.folders.as_slice());
        let called: Vec<_> = all.iter().filter(|it| it.address.name == *name).collect();
        let living: Vec<_> = called
            .iter()
            .filter(|it| it.stands == Stands::Living)
            .collect();
        let beside = living
            .iter()
            .find(|it| Some(it.address.folders.as_slice()) == folder);
        if let Some(found) = beside {
            return Ok(found);
        }
        match living.as_slice() {
            [found] => Ok(found),
            [] => called
                .first()
                .map(|gone| **gone)
                .ok_or_else(|| FindAddressError::Unknown {
                    address: typed.to_owned(),
                    nearest: nearest(all.iter().copied(), name, session),
                }),
            several => Err(FindAddressError::Ambiguous {
                address: typed.to_owned(),
                matches: several
                    .iter()
                    .map(|it| match session {
                        Some(session) => at(it, session),
                        None => it.address(),
                    })
                    .collect(),
            }),
        }
    }

    /// The sessions that may be meant by their name alone, which is no address.
    fn sessions_called(&self, name: &str) -> Vec<Address> {
        let living = self.projects.iter().flat_map(living);
        living
            .flat_map(sessions_of)
            .filter(|it| matches!(it, Address::Session { session, .. } if *session == *name))
            .take(NEAREST)
            .collect()
    }
}

fn read<'a>(
    typed: &str,
    project: &'a KnownProject,
) -> Result<&'a [KnownWorkspace], FindAddressError> {
    match &project.workspaces {
        KnownWorkspaces::Read(workspaces) => Ok(workspaces),
        KnownWorkspaces::NotRead { reason } => Err(FindAddressError::NotKnownNow {
            address: typed.to_owned(),
            reason: not_read(&project.name, reason),
        }),
    }
}

fn not_read(project: &ProjectName, reason: &str) -> String {
    format!("the workspaces of `{project}` were not read: {reason}")
}

impl KnownWorkspace {
    fn address(&self) -> Address {
        Address::Workspace {
            workspace: self.address.clone(),
        }
    }

    /// The one that has the mail to this workspace, or why it is not known which one that is.
    fn holder(&self) -> Result<Holder, String> {
        let placed_at = match &self.placed {
            Placed::At(placed_at) => Some(*placed_at),
            Placed::NotSaid => None,
            Placed::NotRead { reason } => {
                let address = &self.address;
                return Err(format!(
                    "the record of the workspace `{address}` was not read: {reason}"
                ));
            }
        };
        Ok(Holder::Workspace {
            address: self.address.clone(),
            placed_at,
        })
    }

    /// The same for whoever `typed` its address.
    fn known_as(&self, typed: &str) -> Result<Holder, FindAddressError> {
        self.holder()
            .map_err(|reason| FindAddressError::NotKnownNow {
                address: typed.to_owned(),
                reason,
            })
    }
}

fn living(project: &KnownProject) -> impl Iterator<Item = &KnownWorkspace> {
    let workspaces = match &project.workspaces {
        KnownWorkspaces::Read(workspaces) => workspaces.as_slice(),
        KnownWorkspaces::NotRead { .. } => &[],
    };
    workspaces.iter().filter(|it| it.stands == Stands::Living)
}

fn at(workspace: &KnownWorkspace, session: &SessionName) -> Address {
    Address::from(SessionAddress {
        session: session.clone(),
        workspace: workspace.address.clone(),
    })
}

fn sessions_of(workspace: &KnownWorkspace) -> impl Iterator<Item = Address> {
    workspace.sessions.keys().map(|it| at(workspace, it))
}

/// The workspaces whose names are like `name`, or the sessions in them when a `session` was typed, those that are called
/// so first.
fn nearest<'a>(
    workspaces: impl IntoIterator<Item = &'a KnownWorkspace>,
    name: &WorkspaceName,
    session: Option<&SessionName>,
) -> Vec<Address> {
    let mut alike: Vec<_> = workspaces
        .into_iter()
        .filter(|it| it.stands == Stands::Living)
        .map(|it| {
            (
                strsim::levenshtein(it.address.name.as_str(), name.as_str()),
                it,
            )
        })
        .filter(|(distance, _)| *distance <= 2)
        .flat_map(|(distance, it)| {
            let Some(session) = session else {
                return vec![(distance, false, it.address())];
            };
            let named = it.sessions.keys();
            let named = named.map(|called| (distance, called != session, at(it, called)));
            named.collect()
        })
        .collect();
    alike.sort();
    alike
        .into_iter()
        .map(|(_, _, address)| address)
        .take(NEAREST)
        .collect()
}
