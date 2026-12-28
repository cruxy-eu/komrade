//! A workspace that is to start from a pull request or an issue which I name by words of its title.

use std::collections::BTreeSet;

use chrono::{DateTime, Utc};
use komrade_kernel::Repository;

use super::looking_up::REMEMBERED_FOR;
use super::proposing::{MOST_PROPOSALS, ProposeWorkspace, alike, gives_a_name};
use super::{Output, RequestId, Workspaces};
use crate::item::{AskForge, Extent, ForgeItem, FoundTitles, ItemKind, TitleWords};

/// Words that are looked for in the titles of `repositories`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct TitleSearch {
    words: TitleWords,
    repositories: BTreeSet<Repository>,
}

/// What the forges found last, when each of them answered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct TitlesSaid {
    search: TitleSearch,
    items: Vec<ForgeItem>,
    extent: Extent,
    at: DateTime<Utc>,
}

impl TitlesSaid {
    /// Whether it says what a forge finds for `search`: it was the same one, or it found everything for fewer words.
    fn covers(&self, search: &TitleSearch) -> bool {
        let of = &self.search;
        let has_the_words = match self.extent {
            Extent::Everything => search.words.include(&of.words),
            Extent::Newest => search.words == of.words,
        };
        has_the_words && of.repositories.is_superset(&search.repositories)
    }

    fn is_fresh(&self, now: DateTime<Utc>) -> bool {
        now - self.at < REMEMBERED_FOR
    }

    /// What it found of `search`, as of then once that is a while ago.
    fn items_of(&self, search: &TitleSearch, now: DateTime<Utc>) -> Vec<ForgeItem> {
        let is_meant = |it: &&ForgeItem| {
            search.repositories.contains(&it.repository) && search.words.are_in(&it.title)
        };
        let as_of = (!self.is_fresh(now)).then_some(self.at);
        let items = self.items.iter().filter(is_meant).cloned();
        items
            .map(|item| ForgeItem {
                as_of: item.as_of.or(as_of),
                ..item
            })
            .collect()
    }
}

impl Workspaces {
    /// Asks which titles have the words that I typed, or goes on without them when there is nothing to look for.
    ///
    /// A forge is asked only when that may show me something: not again for what it said within a minute, and not when
    /// what is there already fills the list.
    pub(super) fn propose_words(
        &mut self,
        id: RequestId,
        asked: ProposeWorkspace,
        now: DateTime<Utc>,
    ) -> Output {
        let Some((search, is_full)) = self.title_search(&asked) else {
            return self.read_for_words(id, asked, Vec::new());
        };
        let said = self.titles_said.as_ref();
        let is_said = said.is_some_and(|it| it.is_fresh(now) && it.covers(&search));
        let ask = match is_said || is_full {
            true => AskForge::Known,
            false => asked.ask,
        };
        let TitleSearch {
            words,
            repositories,
        } = search.clone();
        self.finding_titles.insert(id, (asked, search));
        Output::FindTitles {
            id,
            words,
            repositories,
            ask,
        }
    }

    /// What to look for, and whether the workspaces that have those words fill the list. `None` for nothing.
    fn title_search(&self, asked: &ProposeWorkspace) -> Option<(TitleSearch, bool)> {
        let words = TitleWords::of(&asked.input)?;
        // What is wrong with the project is said by what goes on without a search.
        let (project, workspaces, _) = self.loaded_project(&asked.project).ok()?;
        let mut repositories = self.repositories_of(&asked.project, project);
        if !asked.repositories.is_empty() {
            repositories.retain(|it| asked.repositories.contains(it));
        }
        if repositories.is_empty() {
            return None;
        }
        // The first one is what I typed itself. What gives no name leaves room.
        let others = MOST_PROPOSALS - 1;
        let is_full = gives_a_name(asked)
            && asked.name.is_none()
            && asked.branch.is_none()
            && alike(asked, workspaces.values()).take(others).count() == others;
        let search = TitleSearch {
            words,
            repositories,
        };
        Some((search, is_full))
    }

    /// The titles were `found` that the request `id` looked for.
    pub(super) fn titles_found(
        &mut self,
        id: RequestId,
        found: FoundTitles,
        now: DateTime<Utc>,
    ) -> Vec<Output> {
        let Some((asked, search)) = self.finding_titles.remove(&id) else {
            return Vec::new();
        };
        let mut items: Vec<ForgeItem> = Vec::new();
        match found.extent {
            Some(extent) => {
                self.titles_said = Some(TitlesSaid {
                    search,
                    items: found.items.clone(),
                    extent,
                    at: now,
                });
            }
            None => {
                let said = self.titles_said.as_ref().filter(|it| it.covers(&search));
                items.extend(said.into_iter().flat_map(|it| it.items_of(&search, now)));
            }
        }
        for item in found.items {
            let is_it =
                |it: &&mut ForgeItem| it.repository == item.repository && it.number == item.number;
            match items.iter_mut().find(is_it) {
                Some(it) if it.as_of.is_some() && item.as_of.is_none() => *it = item,
                Some(_) => {}
                None => items.push(item),
            }
        }
        items.sort_by_key(|item| matches!(item.kind, ItemKind::Issue { .. }));
        vec![self.read_for_words(id, asked, items)]
    }
}
