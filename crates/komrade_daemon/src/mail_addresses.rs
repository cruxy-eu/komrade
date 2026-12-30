//! Which addresses there are, and who is the agent of a session: what the fleet, the workspaces and the sessions know,
//! as the mail asks for it.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use komrade_control_server::FeatureServer;
use komrade_fleet_server::FleetServer;
use komrade_kernel::{ProjectName, SessionAddress, SessionId, SessionName, WorkspaceAddress};
use komrade_walkie_talkie::{
    AddressBook, Addresses, AddressesError, AgentProcess, AgentRuns, Agents, Ended, KnownProject,
    KnownWorkspace, KnownWorkspaces, Placed, Rests, Speaks, Stands,
};
use komrade_workspaces_api::{
    Contents, ProjectStatus, ProjectTree, Tree, UnfinishedWork, Workspace,
};

use crate::control::Mounted;
use crate::workspaces::hub_projects;

/// The addresses of this daemon.
pub(crate) struct AddressesHere {
    pub(crate) fleet: Option<FleetServer>,
    pub(crate) mounted: Arc<Mounted>,
}

impl Addresses for AddressesHere {
    async fn now(&self) -> Result<AddressBook, AddressesError> {
        let not_running = |feature: &str| AddressesError {
            reason: format!("the {feature} of this daemon does not run"),
        };
        let fleet = self.fleet.as_ref().ok_or_else(|| not_running("fleet"))?;
        let directory = fleet.directory().await;
        let directory = directory.ok_or_else(|| not_running("fleet"))?;
        let sessions = self.mounted.served_sessions.get();
        let sessions = sessions.ok_or_else(|| not_running("feature `sessions`"))?;
        let sessions = sessions.addresses().await.map_err(|error| AddressesError {
            reason: error.to_string(),
        })?;
        let tree = match self.mounted.workspaces.get() {
            Some(workspaces) => workspaces.snapshot().await.ok(),
            None => None,
        };
        let tree = tree.ok_or_else(|| not_running("feature `workspaces`"))?;
        let declared = hub_projects(&directory);
        let names = declared.iter().map(|it| it.name.clone()).collect();
        let (mut known, without_address) = known_workspaces(&names, &tree.state, sessions.of);
        let projects = declared.into_iter().map(|project| {
            let workspaces = known.remove(&project.name);
            KnownProject {
                // The workspaces hear of a new project a moment after the fleet has it.
                workspaces: workspaces.unwrap_or_else(being_read),
                name: project.name,
                aliases: project.aliases,
            }
        });
        Ok(AddressBook {
            me: directory.me().clone(),
            projects: projects.collect(),
            without_address,
            not_read: sessions.not_read,
            mains: sessions.mains,
        })
    }
}

impl Agents for AddressesHere {
    async fn speaks(&self, session: &SessionId, agent: &AgentProcess) -> Speaks {
        let Some(sessions) = self.mounted.served_sessions.get() else {
            return Speaks::NotKnown {
                reason: "the feature `sessions` of this daemon does not run".to_owned(),
            };
        };
        let speaks = sessions.speaks(session.clone(), agent.run.clone(), agent.process);
        match speaks.await {
            komrade_sessions_server::Speaks::ForTheAgent => Speaks::ForTheAgent,
            komrade_sessions_server::Speaks::ForAnother => Speaks::ForAnother,
            komrade_sessions_server::Speaks::NotKnown { reason } => Speaks::NotKnown { reason },
        }
    }

    async fn rests(&self, session: &SessionId, agent: &AgentProcess, conversation: &str) -> Rests {
        let Some(sessions) = self.mounted.served_sessions.get() else {
            return Rests::NotKnown {
                reason: "the feature `sessions` of this daemon does not run".to_owned(),
            };
        };
        let rests = sessions.rests(
            session.clone(),
            agent.run.clone(),
            agent.process,
            conversation.to_owned(),
        );
        match rests.await {
            komrade_sessions_server::Rests::Yes => Rests::Yes,
            komrade_sessions_server::Rests::No => Rests::No,
            komrade_sessions_server::Rests::ForAnother => Rests::ForAnother,
            komrade_sessions_server::Rests::NotKnown { reason } => Rests::NotKnown { reason },
        }
    }

    async fn runs(&self, session: &SessionId) -> AgentRuns {
        let Some(sessions) = self.mounted.served_sessions.get() else {
            return AgentRuns::NotKnown {
                reason: "the feature `sessions` of this daemon does not run".to_owned(),
            };
        };
        match sessions.agent_runs(session.clone()).await {
            komrade_sessions_server::AgentRuns::Yes => AgentRuns::Yes,
            komrade_sessions_server::AgentRuns::No => AgentRuns::No,
            komrade_sessions_server::AgentRuns::NotKnown { reason } => {
                AgentRuns::NotKnown { reason }
            }
        }
    }
}

fn being_read() -> KnownWorkspaces {
    KnownWorkspaces::NotRead {
        reason: "the workspaces of the project are being read".to_owned(),
    }
}

/// The workspaces of each project of `tree` that is `declared`, each with those of `sessions` that are in it, and those
/// that are nowhere now.
fn known_workspaces(
    declared: &BTreeSet<ProjectName>,
    tree: &Tree,
    sessions: BTreeMap<SessionId, Option<SessionAddress>>,
) -> (BTreeMap<ProjectName, KnownWorkspaces>, BTreeSet<SessionId>) {
    let mut within = BTreeMap::<_, BTreeMap<_, _>>::new();
    let mut without_address = BTreeSet::new();
    for (id, address) in sessions {
        match address {
            Some(address) => {
                let names = within.entry(address.workspace).or_default();
                names.insert(address.session, id);
            }
            None => drop(without_address.insert(id)),
        }
    }
    let known = |project: &ProjectTree| match &project.status {
        ProjectStatus::Ready => {
            let mut workspaces = Vec::new();
            list(&project.contents, &mut within, &mut workspaces);
            KnownWorkspaces::Read(workspaces)
        }
        ProjectStatus::Reading => being_read(),
        ProjectStatus::Unavailable { reason } => KnownWorkspaces::NotRead {
            reason: reason.clone(),
        },
    };
    let mut known = known;
    let projects = tree.projects.iter();
    let projects = projects.filter(|it| declared.contains(&it.name));
    let known: BTreeMap<_, _> = projects.map(|it| (it.name.clone(), known(it))).collect();
    // The sessions hear of a new workspace before the tree has it, and they go on in a clone whose project was removed.
    // Of a project that was not read, nothing is said here.
    for (workspace, sessions) in within {
        let project = &workspace.project;
        let is_read = matches!(known.get(project), Some(KnownWorkspaces::Read(_)));
        if is_read || !declared.contains(project) {
            without_address.extend(sessions.into_values());
        }
    }
    (known, without_address)
}

fn list(
    contents: &Contents,
    sessions: &mut BTreeMap<WorkspaceAddress, BTreeMap<SessionName, SessionId>>,
    known: &mut Vec<KnownWorkspace>,
) {
    let readable = contents.workspaces.iter();
    let readable = readable.map(|it| (&it.address, placed(it), stands(it)));
    // One whose record cannot be read keeps its address, and what runs in it goes on.
    let unreadable = contents.unreadable.iter();
    let unreadable = unreadable.map(|it| {
        let reason = it.reason.clone();
        (&it.address, Placed::NotRead { reason }, Stands::Living)
    });
    for (address, placed, stands) in readable.chain(unreadable) {
        known.push(KnownWorkspace {
            address: address.clone(),
            placed,
            stands,
            sessions: sessions.remove(address).unwrap_or_default(),
        });
    }
    for folder in &contents.folders {
        list(&folder.contents, sessions, known);
    }
}

fn placed(workspace: &Workspace) -> Placed {
    workspace.placed_at.map_or(Placed::NotSaid, Placed::At)
}

fn stands(workspace: &Workspace) -> Stands {
    let ends = workspace.unfinished.as_ref().map(|it| it.work);
    match ends {
        Some(UnfinishedWork::Removing) => Stands::Ended(Ended::Removed),
        Some(UnfinishedWork::Archiving) => Stands::Ended(Ended::Archived),
        Some(UnfinishedWork::Making) | None if workspace.archived_at.is_some() => {
            Stands::Ended(Ended::Archived)
        }
        Some(UnfinishedWork::Making) | None => Stands::Living,
    }
}

#[cfg(test)]
mod tests {
    use chrono::DateTime;
    use serde_json::json;

    use super::*;

    #[test]
    fn a_workspace_is_known_with_its_sessions_and_how_it_stands() {
        let workspace = |address: &str, more: serde_json::Value| {
            let mut workspace = json!({
                "address": address, "title": "One", "placement": { "machine": "any" }, "machine": "laptop",
                "repositories": [], "worktrees": [],
            });
            let keys = workspace.as_object_mut().unwrap();
            keys.extend(more.as_object().unwrap().clone());
            workspace
        };
        let tree: Tree = serde_json::from_value(json!({
            "projects": [
                {
                    "name": "kp", "status": "ready", "discovered": [],
                    "workspaces": [
                        workspace("kp/going", json!({ "unfinished": { "work": "removing" } })),
                        workspace("kp/new", json!({
                            "unfinished": { "work": "making" }, "placed_at": "1970-01-01T00:00:00Z",
                        })),
                        workspace("kp/old", json!({ "archived_at": "2026-12-28T10:00:00Z" })),
                    ],
                    "unreadable": [{ "address": "kp/torn", "reason": "it is torn" }],
                    "folders": [{
                        "name": "0.19", "discovered": [], "folders": [],
                        "workspaces": [workspace("kp/0.19/api", json!({}))],
                    }],
                },
                { "name": "gmq", "status": "reading", "workspaces": [], "discovered": [], "folders": [] },
                {
                    "name": "ui", "status": "unavailable", "reason": "the disk is full",
                    "workspaces": [], "discovered": [], "folders": [],
                },
            ],
            "outside": [],
        }))
        .unwrap();
        let sessions = [
            "claude@kp/0.19/api",
            "shell@kp/0.19/api",
            "claude@kp/torn",
            "claude@kp/not-listed-yet",
            "claude@gmq/being-read",
            "claude@new/not-in-the-tree",
            "claude@removed/clone",
        ];

        let id = |of: &str| SessionId::from(format!("the ID of {of}"));
        let sessions = sessions.map(|it| (id(it), Some(it.parse().unwrap())));
        let mut sessions = BTreeMap::from(sessions);
        sessions.insert(id("a free one"), None);

        let declared = ["kp", "gmq", "ui", "new"].map(|it| it.parse().unwrap());
        let (known, without_address) = known_workspaces(&declared.into(), &tree, sessions);

        let nowhere = [
            "a free one",
            "claude@kp/not-listed-yet",
            "claude@removed/clone",
        ];
        assert_eq!(without_address, nowhere.map(id).into());

        let is_not_read = |project: &str| {
            matches!(
                known[&project.parse().unwrap()],
                KnownWorkspaces::NotRead { .. }
            )
        };
        assert!(is_not_read("gmq") && is_not_read("ui"));
        let KnownWorkspaces::Read(workspaces) = &known[&"kp".parse().unwrap()] else {
            panic!("the project was read")
        };
        let said = workspaces.iter().map(|it| {
            for (name, id) in &it.sessions {
                let address = format!("{name}@{}", it.address);
                assert_eq!(id.to_string(), format!("the ID of {address}"));
            }
            let sessions: Vec<_> = it.sessions.keys().map(SessionName::as_str).collect();
            let placed = it.placed.clone();
            (
                it.address.to_string(),
                placed,
                it.stands,
                sessions.join(" "),
            )
        });
        let expected = [
            (
                "kp/going",
                Placed::NotSaid,
                Stands::Ended(Ended::Removed),
                "",
            ),
            (
                "kp/new",
                Placed::At(DateTime::UNIX_EPOCH),
                Stands::Living,
                "",
            ),
            (
                "kp/old",
                Placed::NotSaid,
                Stands::Ended(Ended::Archived),
                "",
            ),
            (
                "kp/torn",
                Placed::NotRead {
                    reason: "it is torn".to_owned(),
                },
                Stands::Living,
                "claude",
            ),
            (
                "kp/0.19/api",
                Placed::NotSaid,
                Stands::Living,
                "claude shell",
            ),
        ];
        let expected = expected.map(|(address, placed, stands, it)| {
            (address.to_owned(), placed, stands, it.to_owned())
        });
        assert_eq!(said.collect::<Vec<_>>(), expected);
    }
}
