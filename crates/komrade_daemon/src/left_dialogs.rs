//! What the hooks of agents left of the dialogs in which they ask me something, for a daemon that did not hear them: it was
//! away, too slow, or gone before it saved that. The hooks only write it, and here alone it is read and taken out.

use std::collections::BTreeSet;
use std::time::Duration;

use komrade_kernel::{QuestionId, SessionId};
use komrade_machine::agent_files::{AgentFiles, AgentFilesError};
use komrade_machine::dialog_files::DialogFiles;
use komrade_questions_api::LeftDialog;
use komrade_questions_server::{LeftIs, QuestionsServer};

use crate::workspaces::ServedSessions;

/// How long it is asked what the sessions are called. A question without the address of its session is better than none.
const CALLED_WITHIN: Duration = Duration::from_secs(2);

pub(crate) struct LeftByHooks {
    dialogs: DialogFiles,
    agents: AgentFiles,
    /// The sessions of which something cannot be read, which is said once.
    unreadable: BTreeSet<SessionId>,
    /// The questions that were refused for good, which is said once as well.
    refused: BTreeSet<QuestionId>,
}

/// Of a session that ended nothing is needed any more once it is kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ItsSession {
    IsThere,
    Ended,
}

struct Left {
    session: SessionId,
    its_session: ItsSession,
    dialogs: Vec<LeftDialog>,
    unreadable: usize,
}

struct Read {
    all: Vec<Left>,
    /// Those of which the whole file cannot be read.
    broken: Vec<(SessionId, AgentFilesError)>,
}

impl LeftByHooks {
    pub(crate) fn new(dialogs: DialogFiles, agents: AgentFiles) -> Self {
        Self {
            dialogs,
            agents,
            unreadable: BTreeSet::new(),
            refused: BTreeSet::new(),
        }
    }

    /// Tells `questions` what they do not know of it, and takes out what they have kept. The rest stays for the next time.
    pub(crate) async fn take(
        &mut self,
        questions: &QuestionsServer,
        sessions: Option<&dyn ServedSessions>,
    ) {
        let (dialogs, agents) = (self.dialogs.clone(), self.agents.clone());
        let read = tokio::task::spawn_blocking(move || read(&dialogs, &agents)).await;
        let Read { all, broken } = match read {
            Ok(Ok(read)) => read,
            Ok(Err(error)) => return not_known(&error),
            Err(_) => return,
        };
        for (session, error) in broken {
            if self.unreadable.insert(session) {
                not_known(&error);
            }
        }
        let is_new = |it: &LeftDialog| match it {
            LeftDialog::Open { .. } | LeftDialog::Ended { .. } => !questions.knows(it.id()),
            LeftDialog::Kept { .. } => false,
        };
        let called = match sessions {
            Some(sessions) if all.iter().flat_map(|it| &it.dialogs).any(is_new) => {
                let called = tokio::time::timeout(CALLED_WITHIN, sessions.addresses()).await;
                called.ok().and_then(Result::ok)
            }
            Some(_) | None => None,
        };
        for left in all {
            if left.unreadable > 0 && self.unreadable.insert(left.session.clone()) {
                let (session, dialogs) = (&left.session, left.unreadable);
                tracing::warn!(%session, dialogs, "what an agent asked is left in a way that this komrade cannot read");
            }
            let address = called
                .as_ref()
                .and_then(|it| it.of.get(&left.session)?.as_ref());
            let mut done = Vec::new();
            for dialog in left.dialogs {
                let taken = questions
                    .take_left(&left.session, address, dialog.clone())
                    .await;
                let has_ended = left.its_session == ItsSession::Ended;
                let is_done = match taken {
                    LeftIs::Done => has_ended || matches!(dialog, LeftDialog::Ended { .. }),
                    LeftIs::NotKept => false,
                    LeftIs::Refused(error) => {
                        if self.refused.insert(dialog.id().clone()) {
                            tracing::warn!(%error, question = %dialog.id(), "what an agent asked is not taken from what its hooks left");
                        }
                        // Its text would stay for ever.
                        has_ended
                    }
                };
                if is_done {
                    done.push(dialog);
                }
            }
            if !done.is_empty() {
                self.take_out(left.session, left.its_session, done).await;
            }
        }
    }

    /// The hooks may have left more since it was read.
    async fn take_out(&self, session: SessionId, its_session: ItsSession, done: Vec<LeftDialog>) {
        let dialogs = self.dialogs.clone();
        let rest = move |it: LeftDialog| match (done.contains(&it), its_session) {
            (false, _) => Some(it),
            (true, ItsSession::IsThere) => Some(it.kept()),
            (true, ItsSession::Ended) => None,
        };
        let taken_out = tokio::task::spawn_blocking(move || {
            dialogs.change(&session, |left: Vec<LeftDialog>| {
                left.into_iter().filter_map(rest).collect()
            })
        });
        if let Ok(Err(error)) = taken_out.await {
            not_known(&error);
        }
    }
}

fn read(dialogs: &DialogFiles, agents: &AgentFiles) -> Result<Read, AgentFilesError> {
    let sessions = dialogs.sessions()?;
    let there = agents.sessions()?;
    let (mut all, mut broken) = (Vec::new(), Vec::new());
    for session in sessions {
        match dialogs.read(&session) {
            Ok(left) => all.push(Left {
                its_session: match there.contains(&session) {
                    true => ItsSession::IsThere,
                    false => ItsSession::Ended,
                },
                session,
                dialogs: left.known,
                unreadable: left.unreadable,
            }),
            Err(error) => broken.push((session, error)),
        }
    }
    Ok(Read { all, broken })
}

fn not_known(error: &AgentFilesError) {
    tracing::warn!(%error, "what agents asked while no daemon heard them may not be known");
}

#[cfg(test)]
mod tests {
    use chrono::Utc;
    use komrade_agent_status::{AgentReport, AgentRun, Moment};
    use komrade_agents::{AgentCli, AgentEvent};
    use komrade_control_api::RunId;
    use komrade_control_server::FeatureServer as _;
    use komrade_kernel::SessionAddress;
    use komrade_questions::{
        Asker, Askers, AskersError, KeptQuestion, MemoryQuestionStore, QuestionRef,
        QuestionStore as _, QuestionsConfig, SeenInTerminals, StillAsks,
    };
    use komrade_questions_api::{
        AnsweredWhere, Ask, Asked, DialogEnded, EndedWith, Facts, How, Part, PartGiven, Pick,
        QuestionText, Speaker, Standing, Timestamp, question_of_dialog,
    };
    use komrade_questions_server::NoMail;
    use std::path::Path;

    use super::*;

    /// Every agent went on since it asked.
    struct AllWentOn;

    impl Askers for AllWentOn {
        async fn still_asks(&self, _: &Asker) -> StillAsks {
            StillAsks::WentOn
        }

        async fn refs(&self, _: Option<&SessionAddress>) -> Vec<QuestionRef> {
            Vec::new()
        }

        async fn in_terminals(&self) -> Result<SeenInTerminals, AskersError> {
            Ok(SeenInTerminals::default())
        }
    }

    fn speaker(order: u64) -> Speaker {
        Speaker {
            run: "one".to_owned(),
            process: Some(31),
            helper: None,
            prompt: Some("p1".to_owned()),
            order,
        }
    }

    fn ask(dialog: &str) -> Ask {
        Ask {
            id: question_of_dialog("one", dialog),
            speaker: speaker(10),
            standing: Standing::StandsStill,
            asked: Asked::Choice {
                parts: vec![Part {
                    text: QuestionText::new("What is it called?"),
                    title: None,
                    background: None,
                    choices: Vec::new(),
                    advice: None,
                    pick: Pick::One,
                    is_cut: false,
                }],
            },
            asked_at: "2026-06-25T13:58:02Z".parse().unwrap(),
            answered: AnsweredWhere::Here,
            facts: Facts::default(),
            code: vec![],
            ticket: None,
        }
    }

    fn kit() -> PartGiven {
        PartGiven {
            words: Some(QuestionText::new("Kit")),
            ..PartGiven::default()
        }
    }

    /// Long before a daemon starts.
    fn at() -> Timestamp {
        "2026-06-25T13:59:10Z".parse().unwrap()
    }

    fn ended(dialog: &str) -> DialogEnded {
        DialogEnded {
            id: question_of_dialog("one", dialog),
            speaker: speaker(20),
            at: at(),
            ended: EndedWith::Answer {
                reads: vec![vec![kit()]],
            },
        }
    }

    async fn over(store: &MemoryQuestionStore) -> QuestionsServer {
        let (run, config) = (RunId::from_random_bits(7), QuestionsConfig::default());
        let started = QuestionsServer::start(AllWentOn, NoMail, store.clone(), config, run).await;
        started.unwrap().0
    }

    fn report() -> AgentReport {
        AgentReport {
            cli: AgentCli::Claude,
            run: AgentRun::new("one"),
            process: Some(31),
            moment: Moment {
                at: "2026-06-25T13:58:00Z".parse().unwrap(),
                order: 1,
            },
            conversation: None,
            wants: None,
            event: AgentEvent::Started,
        }
    }

    fn left_in(dir: &Path) -> LeftByHooks {
        LeftByHooks::new(
            DialogFiles::new(dir.join("dialogs")),
            AgentFiles::new(dir.join("agent-files")),
        )
    }

    /// Has it looked again and again, until `is_so`.
    async fn takes_until(
        left: &mut LeftByHooks,
        questions: &QuestionsServer,
        is_so: impl Fn() -> bool,
    ) {
        let looks = async {
            while !is_so() {
                left.take(questions, None).await;
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        };
        let looks = tokio::time::timeout(Duration::from_secs(20), looks).await;
        looks.expect("it never was so");
    }

    #[tokio::test]
    async fn what_was_asked_and_answered_while_no_daemon_ran_is_on_disk_until_the_decision_log_has_it()
     {
        let dir = tempfile::tempdir().unwrap();
        let mut hooks = left_in(dir.path());
        let (files, agents) = (hooks.dialogs.clone(), hooks.agents.clone());
        let session = SessionId::from("a1b2c3d4");
        agents.take(&session, report()).unwrap();
        let first = LeftDialog::Ended {
            ask: Some(ask("first")),
            ended: ended("first"),
        };
        let second = LeftDialog::Open { ask: ask("second") };
        let both = vec![first, second.clone()];
        files.change(&session, |_| both.clone()).unwrap();
        let left = || files.read::<LeftDialog>(&session).unwrap().known;

        let store = MemoryQuestionStore::new();
        let questions = over(&store).await;
        store.fails("the disk is full");
        hooks.take(&questions, None).await;
        let id = question_of_dialog("one", "first");
        assert_eq!(left(), both, "a daemon that ends now would lose it");

        store.works_again();
        let kept = LeftDialog::Kept { id: id.clone() };
        let expected = [second, kept];
        let is_taken_out = || expected.iter().all(|it| left().contains(it));
        takes_until(&mut hooks, &questions, is_taken_out).await;
        let rows = store.load(10).await.unwrap().questions;
        let row = rows.iter().find_map(|it| match it {
            KeptQuestion::Over(over) if over.question.id == id => Some(over),
            KeptQuestion::Over(_) | KeptQuestion::Open { .. } => None,
        });
        assert_eq!(row.unwrap().at, at());

        // Its session ended, and with it what is known of its agent.
        agents.keep_only(&BTreeSet::new()).unwrap();
        let is_gone = || files.sessions().unwrap().is_empty();
        takes_until(&mut hooks, &questions, is_gone).await;
    }

    #[tokio::test]
    async fn what_a_daemon_that_runs_did_not_hear_it_finds_as_it_looks() {
        let dir = tempfile::tempdir().unwrap();
        let mut hooks = left_in(dir.path());
        let questions = over(&MemoryQuestionStore::new()).await;
        hooks.take(&questions, None).await;
        let left = LeftDialog::Ended {
            ask: Some(ask("first")),
            ended: DialogEnded {
                at: Utc::now(),
                ..ended("first")
            },
        };
        let session = "a1b2c3d4".into();
        hooks.dialogs.change(&session, |_| vec![left]).unwrap();
        hooks.take(&questions, None).await;
        let list = questions.snapshot().await.unwrap().state;
        let over = list.over(&question_of_dialog("one", "first")).unwrap();
        let given = Some(vec![kit()]);
        assert_eq!(over.how, How::InItsTerminal { given });
    }

    #[tokio::test]
    async fn what_the_questions_refuse_goes_with_its_session_and_what_cannot_be_read_stays() {
        let dir = tempfile::tempdir().unwrap();
        let mut hooks = left_in(dir.path());
        let refused = LeftDialog::Ended {
            ask: Some(Ask {
                asked: Asked::Choice { parts: Vec::new() },
                ..ask("first")
            }),
            ended: ended("first"),
        };
        let session = SessionId::from("a1b2c3d4");
        let left = vec![refused.clone()];
        hooks.dialogs.change(&session, |_| left).unwrap();
        hooks.agents.take(&session, report()).unwrap();
        let other = SessionId::from("b2c3d4e5");
        hooks.dialogs.change(&other, |_| vec![1]).unwrap();
        std::fs::write(dir.path().join("dialogs/c3d4e5f6.dialogs"), "{ not so").unwrap();

        let questions = over(&MemoryQuestionStore::new()).await;
        for _ in 0..2 {
            hooks.take(&questions, None).await;
        }
        assert!(!questions.knows(&question_of_dialog("one", "first")));
        let left = hooks.dialogs.read::<LeftDialog>(&session).unwrap();
        assert_eq!(left.known, [refused]);
        assert_eq!(hooks.dialogs.sessions().unwrap().len(), 3);

        hooks.agents.keep_only(&BTreeSet::new()).unwrap();
        hooks.take(&questions, None).await;
        let mut there = hooks.dialogs.sessions().unwrap();
        there.sort();
        assert_eq!(there, [other, "c3d4e5f6".into()]);
    }
}
