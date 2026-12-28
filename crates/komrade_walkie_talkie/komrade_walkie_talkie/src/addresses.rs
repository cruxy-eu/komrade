//! Who can be written to now, and whom a typed address means.

use std::collections::{BTreeMap, BTreeSet};

use komrade_kernel::{
    Address, FolderName, KomradeName, ProjectName, SessionAddress, SessionId, SessionName,
    WorkspaceAddress, WorkspaceName,
};

use crate::message::Holder;

/// Every address that this daemon knows now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AddressBook {
    pub me: KomradeName,
    pub projects: Vec<KnownProject>,
    /// The sessions that are there and have no address now. Each reads its mail once it has one again.
    pub without_address: BTreeSet<SessionId>,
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
    pub stands: Stands,
    /// Its sessions that have an address, each by the name it has now.
    pub sessions: BTreeMap<SessionName, SessionId>,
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
            Address::Workspace { .. } => None,
            Address::Session { session, workspace } => {
                let mut all = self.projects.iter().flat_map(living);
                let found = all.find(|it| it.address == *workspace)?;
                let id = found.sessions.get(session)?.clone();
                Some(Holder::Session { id })
            }
        }
    }

    /// What `holder` is called now: nothing when it is a session that ended, or one of a workspace that did.
    pub fn address_of(&self, holder: &Holder) -> Option<Address> {
        let Holder::Session { id } = holder else {
            return Some(self.my_address());
        };
        let mut all = self.projects.iter().flat_map(living);
        all.find_map(|workspace| {
            let mut sessions = workspace.sessions.iter();
            let (name, _) = sessions.find(|(_, it)| *it == id)?;
            Some(at(workspace, name))
        })
    }

    /// What `holder` is called now, or else the address that they had `last`, when their session ended or has none
    /// now, in a workspace that is there.
    ///
    /// # Errors
    ///
    /// [`FindAddressError`] when nobody reads mail there any more, or when that is not known.
    pub(crate) fn last_of(
        &self,
        holder: &Holder,
        last: &Address,
    ) -> Result<Address, FindAddressError> {
        match self.address_of(holder) {
            Some(address) => Ok(address),
            None => self.place(&last.to_string(), None).map(|_| last.clone()),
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

    /// The sessions of `workspace`, as many as a refusal names.
    pub(crate) fn sessions_in(&self, workspace: &WorkspaceAddress) -> Vec<Address> {
        let mut all = self.projects.iter().flat_map(living);
        let found = all.find(|it| it.address == *workspace);
        let sessions = found.into_iter().flat_map(sessions_of);
        sessions.take(NEAREST).collect()
    }

    pub fn my_address(&self) -> Address {
        Address::Name {
            name: self.me.clone(),
        }
    }

    /// Whether nothing will ever be sent from `address` again, because its workspace ended.
    pub fn is_gone(&self, address: &Address) -> bool {
        let (Address::Workspace { workspace } | Address::Session { workspace, .. }) = address
        else {
            return false;
        };
        let Some(project) = self.project(&workspace.project) else {
            return false;
        };
        let KnownWorkspaces::Read(workspaces) = &project.workspaces else {
            return false;
        };
        let known = workspaces.iter().find(|it| it.address == *workspace);
        // Whoever wrote was in a workspace once, so one that is not there any more was removed.
        known.is_none_or(|it| it.stands != Stands::Living)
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
                        None => Address::Workspace {
                            workspace: it.address.clone(),
                        },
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
            reason: format!(
                "the workspaces of `{}` were not read: {reason}",
                project.name
            ),
        }),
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

/// The sessions of the workspaces whose names are like `name`, those that are called `session` first.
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
            let named = it.sessions.keys();
            named.map(move |called| (distance, Some(called) != session, at(it, called)))
        })
        .collect();
    alike.sort();
    alike
        .into_iter()
        .map(|(_, _, address)| address)
        .take(NEAREST)
        .collect()
}
