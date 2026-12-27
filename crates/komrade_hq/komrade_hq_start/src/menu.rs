//! The lists that drop down in the dialog, which I search by typing.

use std::collections::BTreeMap;

use komrade_kernel::{BranchName, FolderName, ProjectName, Repository};
use komrade_workspaces_api::BranchesToStartFrom;

use crate::places::{self, Places, ProjectPlace};
use crate::preferences::FirstSession;
use crate::state::{BaseChoice, Form};
use crate::view::{MenuLine, MenuView, Symbol};
use crate::words;

/// The most lines that a list draws. More are found by typing.
const MOST_LINES: usize = 60;

/// Which list is open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuOf {
    Project,
    Folder,
    Base,
    Session,
}

/// A list that is open: what I typed in its search, and the line I am at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Menu {
    pub(crate) of: MenuOf,
    pub(crate) query: String,
    pub(crate) at: usize,
}

/// What choosing a line comes to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Choice {
    Project(ProjectName),
    Folder(Vec<FolderName>),
    Base(BaseChoice),
    Session(FirstSession),
}

/// One line of an open list.
pub(crate) struct Line {
    pub(crate) choice: Choice,
    pub(crate) shown: MenuLine,
}

/// The lines of `menu` over `form`, and what is said under them.
pub(crate) fn lines(menu: &Menu, form: &Form, places: &Places) -> (Vec<Line>, Option<String>) {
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
    let mut lines = match menu.of {
        MenuOf::Project => projects(form, places, is_found),
        MenuOf::Folder => {
            let mut lines = folders(form, places, is_found);
            let typed = menu.query.trim().trim_matches('/');
            let is_there = lines.iter().any(|line| line.shown.label == typed);
            if !typed.is_empty() && !is_there {
                match places::folders(typed) {
                    Ok(folders) => lines.push(Line {
                        shown: MenuLine {
                            symbol: Some(Symbol::New),
                            hint: words::NEW_FOLDER.to_owned(),
                            ..MenuLine::of(places::path(&folders))
                        },
                        choice: Choice::Folder(folders),
                    }),
                    Err(reason) => note = Some(reason),
                }
            }
            lines
        }
        MenuOf::Base => {
            if form.branches.is_none() {
                note = Some(words::NO_BRANCHES_YET.to_owned());
            }
            bases(form, is_found)
        }
        MenuOf::Session => FirstSession::ALL
            .into_iter()
            .map(|session| Line {
                shown: MenuLine {
                    symbol: Some(Symbol::of(session)),
                    is_chosen: form.session == session,
                    ..MenuLine::of(words::session(session).to_owned())
                },
                choice: Choice::Session(session),
            })
            .collect(),
    };
    if lines.len() > MOST_LINES {
        note = Some(words::more_lines(lines.len() - MOST_LINES));
        lines.truncate(MOST_LINES);
    }
    if lines.is_empty() && note.is_none() {
        note = Some(words::NOTHING_FOUND.to_owned());
    }
    (lines, note)
}

/// The projects under their factories, each with its repositories, by the names of all of which it is found too.
fn projects(form: &Form, places: &Places, is_found: impl Fn(&str) -> bool) -> Vec<Line> {
    let line = |project: &ProjectPlace| {
        let several = Some(&project.repositories).filter(|it| it.len() > 1);
        let hint = several.map(|it| words::repositories(it));
        let shown = MenuLine {
            hint: hint.unwrap_or_default(),
            is_chosen: form.project == project.name,
            ..MenuLine::of(project.name.to_string())
        };
        Line {
            choice: Choice::Project(project.name.clone()),
            shown,
        }
    };
    let mut projects: Vec<&ProjectPlace> = places.projects.iter().collect();
    projects.sort_by_key(|project| &project.factory);
    let mut above = None;
    let mut lines = Vec::new();
    for project in projects {
        let mut line = line(project);
        let MenuLine { label, hint, .. } = &line.shown;
        if !is_found(&format!("{} {label} {hint}", project.factory)) {
            continue;
        }
        if above.replace(&project.factory) != Some(&project.factory) {
            line.shown.heading = Some(project.factory.to_string());
        }
        lines.push(line);
    }
    lines
}

fn folders(form: &Form, places: &Places, is_found: impl Fn(&str) -> bool) -> Vec<Line> {
    let known = places.project(&form.project).map(|it| &it.folders);
    let known = known.into_iter().flatten().cloned();
    let line = |folders: Vec<FolderName>| {
        let label = match folders.as_slice() {
            [] => words::NO_FOLDER.to_owned(),
            folders => places::path(folders),
        };
        Line {
            shown: MenuLine {
                symbol: Some(Symbol::Folder),
                is_chosen: form.folders == folders,
                ..MenuLine::of(label)
            },
            choice: Choice::Folder(folders),
        }
    };
    let all = std::iter::once(Vec::new()).chain(known).map(line);
    all.filter(|line| is_found(&line.shown.label)).collect()
}

fn bases(form: &Form, is_found: impl Fn(&str) -> bool) -> Vec<Line> {
    let mut having = BTreeMap::<&BranchName, Vec<&str>>::new();
    let known = form.branches.iter().flat_map(|it| touched(form, it));
    let mut repositories = 0;
    for (repository, branches) in known {
        repositories += 1;
        for branch in branches {
            having.entry(branch).or_default().push(repository.name());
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

/// The repositories that a workspace of `form` may touch, each with its branches.
fn touched<'a>(
    form: &'a Form,
    known: &'a BranchesToStartFrom,
) -> impl Iterator<Item = (&'a Repository, &'a std::collections::BTreeSet<BranchName>)> {
    let taken = form.repositories.taken();
    let all = known.repositories.iter();
    all.map(|it| (&it.repository, &it.branches))
        .filter(move |(repository, _)| taken.is_empty() || taken.contains(repository))
}

/// What the window shows of `menu`.
pub(crate) fn view(menu: &Menu, form: &Form, places: &Places) -> MenuView {
    let (lines, note) = lines(menu, form, places);
    MenuView {
        of: menu.of,
        asks: words::asks(menu.of),
        query: menu.query.clone(),
        lines: lines
            .into_iter()
            .enumerate()
            .map(|(at, line)| MenuLine {
                is_at: at == menu.at,
                ..line.shown
            })
            .collect(),
        note,
    }
}
