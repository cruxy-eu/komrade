//! The lists that drop down in the dialog, which I search by typing.

use std::collections::BTreeMap;

use komrade_hq_shell::by_path;
use komrade_kernel::{BranchName, FolderName};

use crate::places::{self, FoldersAre, Places, ProjectPlace, WorkPlace};
use crate::sessions::InSessions;
use crate::state::{BaseChoice, Form};
use crate::view::{MenuLine, MenuView, Symbol};
use crate::words;

/// The most branches that their list draws. More are found by typing.
const MOST_LINES: usize = 60;

/// Which list is open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuOf {
    /// The projects, each with its folders.
    Project,
    Base,
    /// Who starts first, and with what.
    Session,
}

/// Which list with a search is open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ListOf {
    Project,
    Base,
}

/// What is open over the dialog.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Menu {
    List(List),
    Sessions(InSessions),
}

/// A list that is open, with what I typed in its search.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct List {
    pub(crate) of: ListOf,
    pub(crate) query: String,
    /// The line I am at, by what it chooses: others may arrive above it. None until there is a line.
    pub(crate) at: Option<Choice>,
}

impl List {
    /// Where the line I am at is among `lines`. None when it is gone: no other one is mine.
    pub(crate) fn place_in(&self, lines: &[Line]) -> Option<usize> {
        let at = self.at.as_ref()?;
        lines.iter().position(|line| line.choice == *at)
    }
}

/// What choosing a line comes to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Choice {
    Place(WorkPlace),
    Base(BaseChoice),
}

/// One line of an open list.
pub(crate) struct Line {
    pub(crate) choice: Choice,
    pub(crate) shown: MenuLine,
}

/// The lines of `menu` over `form`, and what is said under them.
pub(crate) fn lines(menu: &List, form: &Form, places: &Places) -> (Vec<Line>, Option<String>) {
    let words: Vec<String> = menu
        .query
        .split_whitespace()
        .map(str::to_lowercase)
        .collect();
    let is_found = |text: &str| {
        let text = text.to_lowercase();
        words.iter().all(|word| text.contains(word.as_str()))
    };
    let mut note = None;
    let lines = match menu.of {
        ListOf::Project => {
            let mut lines = projects(form, places, is_found);
            match new_folder(&menu.query, form, places) {
                Some(Ok(place)) => lines.push(Line {
                    shown: MenuLine {
                        heading: Some(words::NEW_FOLDER.to_owned()),
                        symbol: Some(Symbol::New),
                        ..MenuLine::of(place.path())
                    },
                    choice: Choice::Place(place),
                }),
                Some(Err(reason)) if lines.is_empty() => note = Some(reason),
                Some(Err(_)) | None => {}
            }
            lines
        }
        ListOf::Base => {
            if form.branches.is_none() {
                note = Some(words::NO_BRANCHES_YET.to_owned());
            }
            let mut lines = bases(form, is_found);
            if lines.len() > MOST_LINES {
                note = Some(words::more_lines(lines.len() - MOST_LINES));
                lines.truncate(MOST_LINES);
            }
            lines
        }
    };
    if lines.is_empty() && note.is_none() {
        note = Some(words::NOTHING_FOUND.to_owned());
    }
    (lines, note)
}

/// The projects under their factories, each with its folders below it. The names of its repositories find it too.
fn projects(form: &Form, places: &Places, is_found: impl Fn(&str) -> bool) -> Vec<Line> {
    let mut projects: Vec<&ProjectPlace> = places.projects.iter().collect();
    projects.sort_by_key(|project| &project.factory);
    let mut above = None;
    let mut lines = Vec::new();
    for project in projects {
        let repositories = words::repositories(&project.repositories);
        let mut folders = places.folders_of(&project.name);
        folders.sort_by(|one, other| {
            by_path(
                one.iter().map(FolderName::as_str),
                other.iter().map(FolderName::as_str),
            )
        });
        for folders in std::iter::once(&Vec::new()).chain(folders) {
            let place = WorkPlace {
                project: project.name.clone(),
                folders: folders.clone(),
            };
            let path = place.path();
            if !is_found(&format!("{path} {} {repositories}", project.factory)) {
                continue;
            }
            let is_first = above.replace(&project.factory) != Some(&project.factory);
            lines.push(Line {
                shown: MenuLine {
                    heading: is_first.then(|| project.factory.to_string()),
                    symbol: (!folders.is_empty()).then_some(Symbol::Folder),
                    is_chosen: place == form.place,
                    ..MenuLine::of(path)
                },
                choice: Choice::Place(place),
            });
        }
    }
    lines
}

/// The folder that `query` names and that is not there: one of the project that it starts with, as `platform/0.21`, or
/// of the project that is chosen. None for what may still become a project or a factory. An error says why none is
/// offered.
fn new_folder(query: &str, form: &Form, places: &Places) -> Option<Result<WorkPlace, String>> {
    let is_of_a_path = |c: char| c.is_ascii_alphanumeric() || "_-./".contains(c);
    let words = query.split(|c| !is_of_a_path(c));
    let words: Vec<&str> = words.filter(|word| !word.is_empty()).collect();
    let typed = words.join("-");
    let typed = typed.trim_matches('/');
    let looked_for = query.trim().to_lowercase();
    let is_a_project = |it: &ProjectPlace| it.name.as_str().starts_with(&typed.to_lowercase());
    let is_a_factory = |it: &ProjectPlace| it.factory.as_str().contains(&looked_for);
    let mut projects = places.projects.iter();
    if typed.is_empty() || projects.any(|it| is_a_project(it) || is_a_factory(it)) {
        return None;
    }
    let of_a_project = places.projects.iter().find_map(|project| {
        let below = typed.strip_prefix(project.name.as_str())?;
        Some((project, below.strip_prefix('/')?))
    });
    let chosen = || Some((places.project(&form.place.project)?, typed));
    let (project, path) = of_a_project.or_else(chosen)?;
    let place = |folders| WorkPlace {
        project: project.name.clone(),
        folders,
    };
    let folders = match places::folders(path) {
        Ok(folders) => folders,
        Err(reason) => return Some(Err(reason)),
    };
    match &places.folders {
        FoldersAre::NotSaid => Some(Err(words::FOLDERS_NOT_KNOWN.to_owned())),
        FoldersAre::Said { .. } if places.folders_of(&project.name).contains(&&folders) => None,
        FoldersAre::Said { .. } => Some(Ok(place(folders))),
    }
}

fn bases(form: &Form, is_found: impl Fn(&str) -> bool) -> Vec<Line> {
    let mut having = BTreeMap::<&BranchName, Vec<&str>>::new();
    let mut repositories = 0;
    for known in form.branches_of_the_default_set() {
        repositories += 1;
        for branch in &known.branches {
            let names = having.entry(branch).or_default();
            names.push(known.repository.name());
        }
    }
    let chosen = form.base();
    let line = |label: String, choice: BaseChoice, hint: String, is_chosen: bool| Line {
        shown: MenuLine {
            symbol: Some(Symbol::Branch),
            hint,
            is_chosen,
            is_name: matches!(choice, BaseChoice::Branch(_)),
            ..MenuLine::of(label)
        },
        choice: Choice::Base(choice),
    };
    let default = line(
        words::DEFAULT_BRANCH.to_owned(),
        BaseChoice::Default,
        String::new(),
        chosen.is_none(),
    );
    // The one that I start from is seen without scrolling.
    let (first, rest): (Vec<_>, Vec<_>) = having
        .into_iter()
        .partition(|(branch, _)| Some(*branch) == chosen.as_ref());
    let branches = first.into_iter().chain(rest).map(|(branch, names)| {
        let hint = if names.len() < repositories {
            words::in_repositories(names.into_iter())
        } else {
            String::new()
        };
        let is_chosen = Some(branch) == chosen.as_ref();
        let choice = BaseChoice::Branch(branch.clone());
        line(branch.to_string(), choice, hint, is_chosen)
    });
    let all = std::iter::once(default).chain(branches);
    all.filter(|line| is_found(&line.shown.label)).collect()
}

/// What the window shows of `menu`.
pub(crate) fn view(menu: &List, form: &Form, places: &Places) -> MenuView {
    let (lines, note) = lines(menu, form, places);
    let mine = menu.place_in(&lines);
    MenuView {
        of: menu.of,
        asks: words::asks(menu.of),
        query: menu.query.clone(),
        lines: lines
            .into_iter()
            .enumerate()
            .map(|(at, line)| MenuLine {
                is_at: Some(at) == mine,
                ..line.shown
            })
            .collect(),
        note,
    }
}
