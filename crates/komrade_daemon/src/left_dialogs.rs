//! What the hooks of agents left of the dialogs in which they ask me something, for a daemon that did not hear them: it was
//! away, too slow, or gone before it saved that.

use std::collections::BTreeSet;
use std::time::Duration;

use komrade_kernel::SessionId;
use komrade_machine::agent_files::{AgentFiles, AgentFilesError};
use komrade_questions_api::LeftDialog;
use komrade_questions_server::QuestionsServer;

use crate::workspaces::ServedSessions;

/// How long it is asked what the sessions are called. Nobody is served before that, and a question without the address of
/// its session is better than none.
const CALLED_WITHIN: Duration = Duration::from_secs(2);

/// Tells `questions` what is in `files`.
pub(crate) async fn take(
    questions: &QuestionsServer,
    sessions: Option<&dyn ServedSessions>,
    files: AgentFiles,
) -> Taken {
    let all = {
        let files = files.clone();
        tokio::task::spawn_blocking(move || read(&files).inspect_err(not_known)).await
    };
    let Left { all, ended } = all.ok().and_then(Result::ok).unwrap_or_default();
    let called = match sessions {
        Some(sessions) if !all.is_empty() => {
            tokio::time::timeout(CALLED_WITHIN, sessions.addresses())
                .await
                .ok()
                .and_then(Result::ok)
        }
        Some(_) | None => None,
    };
    for (session, left) in &all {
        let address = called.as_ref().and_then(|it| it.of.get(session)?.as_ref());
        for dialog in left {
            questions.take_left(session, address, dialog.clone());
        }
    }
    Taken {
        questions: questions.clone(),
        files,
        left: Left { all, ended },
    }
}

#[derive(Default)]
struct Left {
    all: Vec<(SessionId, Vec<LeftDialog>)>,
    /// The sessions of them that ended, whose files nobody needs any more.
    ended: BTreeSet<SessionId>,
}

/// What was told to the questions, and is still on disk.
pub(crate) struct Taken {
    questions: QuestionsServer,
    files: AgentFiles,
    left: Left,
}

impl Taken {
    /// Leaves only that it is over of each dialog whose end is in the decision log, as soon as it is, and nothing of a session
    /// that ended.
    pub(crate) async fn leave_once_saved(self) {
        let Left { all, ended } = self.left;
        for (session, left) in all {
            let has_ended = ended.contains(&session);
            // What this komrade cannot read stays for the hook that waits, which then asks nothing again.
            if left.is_empty() && !has_ended {
                continue;
            }
            for dialog in &left {
                if has_ended || matches!(dialog, LeftDialog::Ended { .. }) {
                    self.questions.kept(dialog.id()).await;
                }
            }
            let files = self.files.clone();
            let leaves = move || {
                // Its hooks may have left more since it was read.
                let leave = |it: LeftDialog| match left.contains(&it) {
                    true if has_ended => None,
                    true => Some(it.kept()),
                    false => Some(it),
                };
                let changed = files.change_dialogs(&session, |left: Vec<LeftDialog>| {
                    left.into_iter().filter_map(leave).collect()
                });
                if let Err(error) = changed {
                    not_known(&error);
                }
            };
            let _ = tokio::task::spawn_blocking(leaves).await;
        }
    }
}

fn read(files: &AgentFiles) -> Result<Left, AgentFilesError> {
    let (sessions, there) = (files.sessions_with_dialogs()?, files.sessions()?);
    let all = sessions.iter().map(|session| {
        let left = files.dialogs(session).unwrap_or_else(|error| {
            not_known(&error);
            Vec::new()
        });
        (session.clone(), left)
    });
    let ended = sessions.iter().filter(|it| !there.contains(it));
    Ok(Left {
        all: all.collect(),
        ended: ended.cloned().collect(),
    })
}

fn not_known(error: &AgentFilesError) {
    tracing::warn!(%error, "what agents asked while no daemon ran may not be known");
}

#[cfg(test)]
mod tests {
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
        AnsweredWhere, Ask, Asked, DialogEnded, EndedWith, Facts, How, OpenQuestions, Part,
        PartGiven, Pick, QuestionText, Speaker, Standing, question_of_dialog,
    };
    use komrade_questions_server::NoMail;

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
            ticket: None,
        }
    }

    fn kit() -> PartGiven {
        PartGiven {
            words: Some(QuestionText::new("Kit")),
            ..PartGiven::default()
        }
    }

    fn ended(dialog: &str) -> DialogEnded {
        DialogEnded {
            id: question_of_dialog("one", dialog),
            speaker: speaker(20),
            ended: EndedWith::Answer {
                reads: vec![vec![kit()]],
            },
        }
    }

    /// The questions of a daemon that starts over `store` with what is in `files`.
    async fn starts(files: &AgentFiles, store: &MemoryQuestionStore) -> (QuestionsServer, Taken) {
        let (run, config) = (RunId::from_random_bits(7), QuestionsConfig::default());
        let started = QuestionsServer::start(AllWentOn, NoMail, store.clone(), config, run).await;
        let (questions, _events) = started.unwrap();
        // It works again for whoever starts next.
        store.fails("the disk is full");
        let taken = take(&questions, None, files.clone()).await;
        (questions, taken)
    }

    async fn list(questions: &QuestionsServer) -> OpenQuestions {
        questions.snapshot().await.unwrap().state
    }

    #[tokio::test]
    async fn what_was_asked_and_answered_while_no_daemon_ran_is_kept_to_the_next_one_once() {
        let dir = tempfile::tempdir().unwrap();
        let files = AgentFiles::new(dir.path());
        let session = SessionId::from("a1b2c3d4");
        let report = AgentReport {
            cli: AgentCli::Claude,
            run: AgentRun::new("one"),
            process: Some(31),
            moment: Moment {
                at: "2026-06-25T13:58:00Z".parse().unwrap(),
                order: 1,
            },
            conversation: None,
            event: AgentEvent::Started,
        };
        files.take(&session, report).unwrap();
        let left = vec![
            LeftDialog::Ended {
                ask: Some(ask("first")),
                ended: ended("first"),
            },
            LeftDialog::Open { ask: ask("second") },
        ];
        files.change_dialogs(&session, |_| left).unwrap();

        let left = || files.dialogs::<LeftDialog>(&session).unwrap();
        let before = left();
        let store = MemoryQuestionStore::new();
        let (questions, taken) = starts(&files, &store).await;
        let leaves = tokio::spawn(taken.leave_once_saved());
        let list = list(&questions).await;
        let how = |dialog: &str| {
            list.over(&question_of_dialog("one", dialog))
                .map(|it| &it.how)
        };
        let given = Some(vec![kit()]);
        assert_eq!(how("first"), Some(&How::InItsTerminal { given }));
        assert_eq!(
            how("second"),
            Some(&How::NotKnown),
            "it was asked, and looked at"
        );

        assert_eq!(left(), before, "a daemon that ends now would lose it");

        store.works_again();
        leaves.await.unwrap();
        let id = question_of_dialog("one", "first");
        let kept = store.load(10).await.unwrap().questions;
        let is_it =
            |it: &KeptQuestion| matches!(it, KeptQuestion::Over(it) if it.question.id == id);
        assert!(kept.iter().any(is_it));
        let open = LeftDialog::Open { ask: ask("second") };
        assert_eq!(left(), [LeftDialog::Kept { id }, open]);

        // Its session ended, and with it what is known of its agent.
        files.keep_only(&BTreeSet::new()).unwrap();
        let (_questions, taken) = starts(&files, &store).await;
        store.works_again();
        taken.leave_once_saved().await;
        assert_eq!(files.sessions_with_dialogs().unwrap(), []);
    }

    #[tokio::test]
    async fn a_file_that_cannot_be_read_keeps_no_daemon_from_starting() {
        let dir = tempfile::tempdir().unwrap();
        let files = AgentFiles::new(dir.path());
        std::fs::write(dir.path().join("a1b2c3d4.toml"), "").unwrap();
        std::fs::write(dir.path().join("a1b2c3d4.dialogs"), "{ not so").unwrap();
        let (questions, _) = starts(&files, &MemoryQuestionStore::new()).await;
        assert_eq!(list(&questions).await.over, []);
    }
}
