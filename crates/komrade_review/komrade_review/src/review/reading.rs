//! When a forge is asked what a pull request says in full, and what is known of it.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::Arc;

use super::{Output, Review};
use crate::change::ChangeId;
use crate::content::ChangeSummary;
use crate::contracts::{ContentError, FeedError};
use crate::forge_content::{ContentNow, ForgeContent, KeptContent, KnownContent, LastSaid};
use crate::pull_request::{Checks, PullRequestId, PullRequestSummary};
use crate::vocabulary::{CommitId, ForgeHost, Timestamp};

/// What is known of the pull requests that somebody follows, and of the ones that were followed last.
#[derive(Debug, Clone, Default)]
pub(super) struct Contents {
    of: BTreeMap<PullRequestId, Reading>,
    /// The ones that nobody follows, the one that was let go last at the end.
    let_go: VecDeque<PullRequestId>,
    /// The ones that the store keeps, with when each was read.
    kept: BTreeMap<PullRequestId, Timestamp>,
}

#[derive(Debug, Clone, Default)]
struct Reading {
    known: Option<Arc<KnownContent>>,
    /// Why the last question brought nothing.
    failed: Option<ContentError>,
    /// What the pull request was like when its forge was last asked. None when it is to be asked again.
    asked_at: Option<Seen>,
    question: Question,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum Question {
    #[default]
    None,
    WithTheForge,
}

/// What the feed says of a pull request that makes its content another one.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Seen {
    head: CommitId,
    checks: Checks,
    /// It is another one after a comment too, which changes neither of the others.
    updated_at: Timestamp,
}

impl Seen {
    fn of(pull_request: &PullRequestSummary) -> Self {
        Self {
            head: pull_request.head_commit.clone(),
            checks: pull_request.checks,
            updated_at: pull_request.updated_at,
        }
    }
}

impl Contents {
    /// The store keeps these from the runs before.
    pub(super) fn are_kept(&mut self, kept: Vec<KeptContent>) {
        let kept = kept.into_iter().map(|it| (it.pull_request, it.at));
        self.kept.extend(kept);
    }

    /// The store said what it keeps of `pull_request`. What the forge said since is newer.
    pub(super) fn loaded(
        &mut self,
        pull_request: &PullRequestId,
        content: Option<Box<KnownContent>>,
    ) {
        if let Some(reading) = self.of.get_mut(pull_request)
            && reading.known.is_none()
        {
            reading.known = content.map(|content| Arc::from(*content));
        }
    }

    /// The forge is asked again for `pull_request`. A question that is with it already is as good.
    fn read_again(&mut self, pull_request: &PullRequestId) {
        if let Some(reading) = self.of.get_mut(pull_request)
            && reading.question == Question::None
        {
            reading.asked_at = None;
        }
    }
}

impl Review {
    /// How the forge's part of a change stands of which `summary` is known. None when it has no pull request.
    pub(super) fn content_now(&self, summary: &ChangeSummary) -> Option<ContentNow> {
        let id = summary.pull_request.as_ref()?.id();
        let reading = self.on_forge.of.get(&id);
        let known = reading.and_then(|it| it.known.clone());
        if self.is_off(&ForgeHost::of(&id.repository)) {
            let error = ContentError::NotAnswered {
                error: FeedError::SwitchedOff,
            };
            return Some(ContentNow::NotRead { error, known });
        }
        let failed = reading.and_then(|it| it.failed.clone());
        let is_asked = reading.is_none_or(|it| it.question == Question::WithTheForge);
        Some(match (is_asked, failed, known) {
            (false, Some(error), known) => ContentNow::NotRead { error, known },
            (false, None, Some(known)) => ContentNow::Read(known),
            (true, _, known) | (false, None, known) => ContentNow::Reading { known },
        })
    }

    /// Has what the store keeps of the followed `pull_request` loaded, when nothing is held of it, and asks its forge for its
    /// content, when nobody did since it was another one. While a question is with the forge the next one waits for the
    /// answer.
    pub(super) fn ask_for_the_content(
        &mut self,
        pull_request: &PullRequestSummary,
        outputs: &mut Vec<Output>,
    ) {
        let id = pull_request.id();
        let host = ForgeHost::of(&id.repository);
        if self.on_forge.kept.contains_key(&id) && !self.on_forge.of.contains_key(&id) {
            self.on_forge.of.insert(id.clone(), Reading::default());
            outputs.push(Output::LoadKnownContent {
                pull_request: id.clone(),
            });
        }
        if self.is_off(&host) || !self.known.contains_key(&host) {
            return;
        }
        let seen = Seen::of(pull_request);
        let reading = self.on_forge.of.entry(id.clone()).or_default();
        if reading.question == Question::WithTheForge || reading.asked_at.as_ref() == Some(&seen) {
            return;
        }
        reading.asked_at = Some(seen);
        reading.question = Question::WithTheForge;
        outputs.push(Output::ReadContent {
            host,
            pull_request: id,
        });
    }

    /// The forge answered about `pull_request` at `now`. What nobody holds any more is left out.
    pub(super) fn content_was_read(
        &mut self,
        pull_request: &PullRequestId,
        answer: Result<ForgeContent, ContentError>,
        now: Timestamp,
        outputs: &mut Vec<Output>,
    ) {
        let Some(reading) = self.on_forge.of.get_mut(pull_request) else {
            return;
        };
        reading.question = Question::None;
        reading.failed = match answer {
            Ok(content) => {
                let content = content.up_to(self.config.texts);
                let before = reading.known.as_ref().map(|it| it.at());
                let last = match &mut reading.known {
                    Some(known) => {
                        let (again, last) = known.read_again(content, now);
                        *known = Arc::new(again);
                        last
                    }
                    none @ None => {
                        let known = KnownContent::new(pull_request.clone(), now, content);
                        *none = Some(Arc::new(known));
                        LastSaid::Another
                    }
                };
                let kept = self.on_forge.kept.insert(pull_request.clone(), now);
                match (last, before) {
                    // The store has it from that moment too, so the moment is all that it is told.
                    (LastSaid::AsBefore, Some(at)) if kept == Some(at) => {
                        let pull_request = pull_request.clone();
                        let kept = KeptContent { pull_request, at };
                        outputs.push(Output::NoteSaidAgain { kept, now });
                    }
                    (LastSaid::AsBefore | LastSaid::Another, _) => {
                        let known = reading.known.clone();
                        outputs.extend(known.map(Output::SaveKnownContent));
                    }
                }
                None
            }
            Err(error) => Some(error),
        };
    }

    /// The forges are asked again for the pull requests of the changes that `are_meant`, while somebody follows them.
    pub(super) fn read_contents_again(&mut self, are_meant: impl Fn(&ChangeId) -> bool) {
        for (change, content) in &self.contents {
            if are_meant(change)
                && let Some(pull_request) = &content.summary.pull_request
            {
                self.on_forge.read_again(&pull_request.id());
            }
        }
    }

    /// The forge of `host` delivered, so it may say now what it did not say when it was last asked.
    pub(super) fn ask_after_a_failure(&mut self, host: &ForgeHost) {
        for (pull_request, reading) in &mut self.on_forge.of {
            if reading.failed.is_some()
                && reading.question == Question::None
                && ForgeHost::of(&pull_request.repository) == *host
            {
                reading.asked_at = None;
            }
        }
    }

    /// Lets go of what was read of pull requests that nobody follows, but for the last ones, here and in the store:
    /// `followed` are the others.
    pub(super) fn let_go_of_contents(
        &mut self,
        followed: &BTreeSet<PullRequestId>,
        outputs: &mut Vec<Output>,
    ) {
        let Contents { of, let_go, kept } = &mut self.on_forge;
        let_go.retain(|it| !followed.contains(it));
        let left = of
            .keys()
            .filter(|it| !followed.contains(it) && !let_go.contains(it));
        let left: Vec<PullRequestId> = left.cloned().collect();
        let_go.extend(left);
        while let_go.len() > self.config.kept_contents {
            if let Some(oldest) = let_go.pop_front() {
                of.remove(&oldest);
            }
        }
        while kept.len() > self.config.kept_contents {
            let nobody_looks = kept.iter().filter(|(it, _)| !followed.contains(it));
            let Some((oldest, _)) = nobody_looks.min_by_key(|(_, at)| **at) else {
                break;
            };
            let oldest = oldest.clone();
            kept.remove(&oldest);
            outputs.push(Output::RemoveKnownContent(oldest));
        }
    }
}
