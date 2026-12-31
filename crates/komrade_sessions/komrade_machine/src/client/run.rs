//! The edge of the sessions in one call of the client: it reads the records and the terminals, hands them to the
//! core, asks it one request, and carries out what it returns until it answers. It decides nothing.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::PathBuf;

use chrono::Utc;
use komrade_kernel::SessionAddress;
use komrade_session::{
    Answer, EndTerminalError, EnterLobby, Input, LiveTerminals, Output, Place, Request, Seat,
    Session, SessionAddresses, SessionId, SessionStore, SessionStoreError, Sessions, Sight,
    TerminalState, Terminals, Ticket,
};

use crate::client::Context;
use crate::directory::Directory;
use crate::terminals::PtyTerminals;

/// The sessions of this machine as one call of the client reads them, and the parts that carry out what they ask.
pub(crate) struct Run<'a, C: Context> {
    context: &'a C,
    pub(crate) sessions: Sessions,
    tickets: u64,
}

async fn loaded<C: Context>(
    context: &C,
    places: BTreeMap<PathBuf, Place>,
) -> Result<Sessions, SessionStoreError> {
    let mut sessions = Sessions::new();
    sessions.handle(Input::PlacesStated { places }, Utc::now());
    let records = context.sessions().load().await?;
    sessions.handle(Input::Loaded { sessions: records }, Utc::now());
    Ok(sessions)
}

/// The directory of each of `sessions` that is reached through a symbolic link, as it is without one.
fn resolved_of<'a>(sessions: impl IntoIterator<Item = &'a Session>) -> BTreeMap<PathBuf, PathBuf> {
    sessions
        .into_iter()
        .filter_map(|session| {
            let resolved = session.path.canonicalize().ok()?;
            (resolved != session.path).then(|| (session.path.clone(), resolved))
        })
        .collect()
}

/// What is kept of a session, with its address when it is in a workspace.
#[derive(Debug, Clone)]
pub struct KeptSession {
    pub session: Session,
    pub address: Option<SessionAddress>,
}

/// The session `id` by its record, or `None` when no such session is kept.
///
/// The disk is only asked when the record names no place, and only for the directory of that session: another one may
/// be on a disk that does not answer.
pub(crate) async fn session_kept<C: Context>(
    context: &C,
    places: BTreeMap<PathBuf, Place>,
    id: &SessionId,
) -> Result<Option<KeptSession>, SessionStoreError> {
    let mut sessions = loaded(context, places).await?;
    let Some(session) = sessions.records().iter().find(|it| it.id == *id).cloned() else {
        return Ok(None);
    };
    if session.place == Place::Free {
        let sight = Sight {
            live: LiveTerminals::NotListed {
                reason: "nobody asked".to_owned(),
            },
            resolved: resolved_of([&session]),
            ..Sight::default()
        };
        sessions.handle(Input::Seen { sight }, Utc::now());
    }
    let address = sessions.address_of(&session);
    Ok(Some(KeptSession { session, address }))
}

/// How the terminal of the session `id` stands, or `None` when no such session is kept.
///
/// No disk is asked, so nothing is said of its directory: one may not answer.
pub(crate) async fn terminal_of<C: Context>(
    context: &C,
    id: &SessionId,
) -> Result<Option<TerminalState>, SessionStoreError> {
    let mut sessions = loaded(context, BTreeMap::new()).await?;
    let sight = Sight {
        live: live_terminals(context).await,
        ..Sight::default()
    };
    sessions.handle(Input::Seen { sight }, Utc::now());
    let session = sessions.records().iter().find(|it| it.id == *id);
    Ok(session.map(|it| sessions.state_of(it)))
}

async fn live_terminals<C: Context>(context: &C) -> LiveTerminals {
    match PtyTerminals::new(context.pty()).live().await {
        Ok(live) => LiveTerminals::Listed(live),
        Err(error) => {
            tracing::warn!(%error, "the terminals could not be listed");
            LiveTerminals::NotListed {
                reason: error.reason,
            }
        }
    }
}

/// What the sessions that are kept are called now.
///
/// Neither tmux nor a disk is asked. A session whose place was not kept yet, and whose directory was named through a
/// symbolic link, has none until it was.
pub(crate) async fn addresses_kept<C: Context>(
    context: &C,
    places: BTreeMap<PathBuf, Place>,
) -> Result<SessionAddresses, SessionStoreError> {
    let sessions = loaded(context, places).await?;
    let kept = context.sessions().ids().await?;
    Ok(sessions.addresses(kept))
}

impl<'a, C: Context> Run<'a, C> {
    /// The sessions as they are kept, with the terminals that are alive and the directories that are gone.
    ///
    /// Nobody says here whose the directories are, so each session is where its record says.
    pub(crate) async fn load(context: &'a C) -> Result<Self, SessionStoreError> {
        Self::load_in(context, BTreeMap::new()).await
    }

    /// The same, with whose each directory is, as was stated.
    pub(crate) async fn load_in(
        context: &'a C,
        places: BTreeMap<PathBuf, Place>,
    ) -> Result<Self, SessionStoreError> {
        let mut sessions = loaded(context, places).await?;
        let live = live_terminals(context).await;
        let mut gone = BTreeSet::new();
        let mut unreachable = BTreeMap::new();
        for session in sessions.records() {
            let path = session.path.clone();
            match Directory::at(&path) {
                Directory::There => {}
                Directory::Gone => {
                    gone.insert(path);
                }
                Directory::Unreachable { reason } => {
                    unreachable.insert(path, reason);
                }
            }
        }
        let resolved = resolved_of(sessions.records());
        sessions.handle(
            Input::Seen {
                sight: Sight {
                    live,
                    gone,
                    unreachable,
                    resolved,
                },
            },
            Utc::now(),
        );
        Ok(Self {
            context,
            sessions,
            tickets: 0,
        })
    }

    /// Asks the sessions `request`, and carries out what they return until they answer it.
    pub(crate) async fn ask(&mut self, request: Request) -> Result<Answer, NotAnswered> {
        self.ask_while(request, || true).await
    }

    /// The same, but ends no terminal any more once `is_awaited` says that nobody waits for the answer: that terminal
    /// did not end, then.
    pub(crate) async fn ask_while(
        &mut self,
        request: Request,
        is_awaited: impl Fn() -> bool + Send + Sync,
    ) -> Result<Answer, NotAnswered> {
        self.tickets += 1;
        let ticket = Ticket(self.tickets);
        let store = self.context.sessions();
        let terminals = PtyTerminals::new(self.context.pty());
        let mut outputs: VecDeque<Output> = self
            .sessions
            .handle(Input::Asked { ticket, request }, Utc::now())
            .into();
        while let Some(output) = outputs.pop_front() {
            let input = match output {
                Output::Answer {
                    answer: Answer::Refused(refused),
                    ..
                } => {
                    return Err(NotAnswered {
                        reason: refused.to_string(),
                    });
                }
                Output::Answer {
                    ticket: answered,
                    answer,
                } if answered == ticket => return Ok(answer),
                Output::Answer { ticket, .. } => {
                    tracing::warn!(
                        ?ticket,
                        "the sessions answered a request that was not asked here"
                    );
                    continue;
                }
                Output::Save { ticket, session } => Input::Saved {
                    ticket,
                    result: store.save(&session).await,
                },
                Output::SavePlace {
                    ticket,
                    id,
                    place,
                    renamed,
                } => Input::Saved {
                    ticket,
                    result: store.save_place(&id, &place, renamed.as_ref()).await,
                },
                Output::Remove { ticket, id } => Input::Removed {
                    ticket,
                    result: store.remove(&id).await,
                },
                Output::Start { ticket, start } => Input::Started {
                    ticket,
                    result: terminals.start(&start).await,
                },
                Output::Show { ticket, name, how } => Input::Shown {
                    ticket,
                    result: self.context.seat().show(&name, how).await,
                },
                Output::Rename {
                    ticket,
                    of,
                    from,
                    to,
                } => Input::Renamed {
                    ticket,
                    result: terminals.rename(&of, &from, &to).await,
                },
                Output::End { ticket, name } => {
                    let result = if is_awaited() {
                        terminals.end(&name).await
                    } else {
                        Err(EndTerminalError {
                            name,
                            reason: "nobody waits for its end any more".to_owned(),
                        })
                    };
                    if let Err(error) = &result {
                        tracing::debug!(%error, "a terminal did not end");
                    }
                    Input::Ended { ticket, result }
                }
                Output::EnterLobby(enter) => {
                    enter_lobby(&terminals, self.context.seat(), &enter).await;
                    continue;
                }
                Output::Event(event) => {
                    self.context.tell(event);
                    continue;
                }
                Output::Unexpected { ticket } => {
                    tracing::warn!(
                        ?ticket,
                        "the sessions were handed what no request waits for"
                    );
                    continue;
                }
            };
            outputs.extend(self.sessions.handle(input, Utc::now()));
        }
        Err(NotAnswered {
            reason: "the sessions said nothing more, and gave no answer".to_owned(),
        })
    }
}

/// Why a request got no answer of its own kind.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("the sessions gave no answer: {reason}")]
pub(crate) struct NotAnswered {
    pub(crate) reason: String,
}

impl NotAnswered {
    /// An answer of another kind than the request.
    pub(crate) fn other(answer: &Answer) -> Self {
        Self {
            reason: format!("they answered another request: {answer:?}"),
        }
    }
}

/// Takes whoever looks at a terminal to the lobby, as `enter` says. When it fails, their windows close with the
/// terminal, as they would without a lobby. A lobby that does not start may be there already, so they are taken to it
/// all the same.
async fn enter_lobby<T: Terminals, S: Seat>(terminals: &T, seat: &S, enter: &EnterLobby) {
    let EnterLobby { from, lobby, .. } = enter;
    if let Some(start) = &enter.start
        && let Err(error) = terminals.start(start).await
    {
        tracing::debug!(%error, "could not start the lobby");
    }
    if let Err(error) = seat.announce(lobby, &enter.bulletin.lines).await {
        tracing::debug!(%lobby, %error, "could not announce the removal in the lobby");
    }
    if let Err(error) = seat.move_all(from, lobby).await {
        tracing::warn!(%from, %lobby, %error, "could not send the clients of a removed session to the lobby");
    }
}
