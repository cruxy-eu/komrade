//! The switch of factories: which factory the list is about.
//!
//! It joins what no feature does: the live state of the fleet says which factory each project is of, and the inbox says
//! what needs me in each project. The inbox is told which projects it lists, and knows no factory.

use std::collections::BTreeSet;

use komrade_control_api::{Revision, StreamMessage};
use komrade_fleet_client::{Directory, DirectoryChange, FactoryName, ProjectName};
use komrade_hq_inbox::Waiting;
use komrade_hq_shell::{Kind, Offer, Symbol, Then, Within};

/// A message of the live stream of the fleet.
pub type FleetMessage = StreamMessage<Directory, DirectoryChange>;

/// What the switch says while no factory is chosen, and its first line.
pub const ALL_FACTORIES: &str = "All factories";

/// What reaches the switch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FactoriesInput {
    /// The stream of the fleet brought a message.
    Fleet(FleetMessage),
    Command(FactoriesCommand),
    /// I went to something of `project`, or of none, that the list was not about. The inbox lists everything since.
    WentOutside {
        project: Option<ProjectName>,
    },
}

/// Something I did with the switch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FactoriesCommand {
    /// Have the list about `factory` alone, or about all of them.
    Choose { factory: Option<FactoryName> },
}

/// What happened in the switch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FactoriesEvent {
    /// The list is about these projects from now on.
    ListWithin(Within),
    /// The switch says itself when something of these projects needs me, and of no other: they are those of a factory.
    TellsOf(BTreeSet<ProjectName>),
    /// There is nothing to choose between any more, so there is no switch.
    Gone,
}

/// The factories of the fleet, and the one that the list is about.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Factories {
    /// The fleet as it was last said, and which state of it that is.
    held: Option<(Directory, Revision)>,
    chosen: Option<FactoryName>,
    /// What the inbox was last told to list.
    said: Within,
    /// The projects that the switch was last said to tell of.
    tells_of: BTreeSet<ProjectName>,
}

/// The switch as the window shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SwitchView {
    /// The factory that the list is about, or none for all of them.
    pub chosen: Option<FactoryName>,
    /// Whether something needs me that the list is not about.
    pub another_needs_me: bool,
    /// All factories first, and then each by its name.
    pub lines: Vec<FactoryLine>,
}

/// One line of the list of the switch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FactoryLine {
    /// The factory, or none for all of them.
    pub factory: Option<FactoryName>,
    /// How many things of it need me.
    pub need_me: usize,
    pub is_chosen: bool,
}

/// What the switch calls `factory`, or all of them.
pub fn called(factory: Option<&FactoryName>) -> &str {
    factory.map_or(ALL_FACTORIES, FactoryName::as_str)
}

impl Factories {
    pub fn handle(&mut self, input: FactoriesInput) -> Vec<FactoriesEvent> {
        let was_there = self.has_a_switch();
        match input {
            FactoriesInput::Fleet(message) => self.take(message),
            FactoriesInput::Command(FactoriesCommand::Choose { factory }) => self.chosen = factory,
            FactoriesInput::WentOutside { project } => {
                self.said = Within::Everything;
                self.chosen = project.and_then(|project| self.factory_of(&project));
            }
        }
        let is_there = self.has_a_switch();
        if !is_there || !self.names().any(|name| Some(name) == self.chosen.as_ref()) {
            self.chosen = None;
        }
        let mut events = Vec::new();
        let tells_of = self.tells_of();
        if tells_of != self.tells_of {
            self.tells_of = tells_of.clone();
            events.push(FactoriesEvent::TellsOf(tells_of));
        }
        let within = self.within();
        if within != self.said {
            self.said = within.clone();
            events.push(FactoriesEvent::ListWithin(within));
        }
        if was_there && !is_there {
            events.push(FactoriesEvent::Gone);
        }
        events
    }

    /// Takes in a message of the fleet. A change that is not later than what is held is left out.
    fn take(&mut self, message: FleetMessage) {
        match message {
            StreamMessage::Snapshot(snapshot) | StreamMessage::Resync(snapshot) => {
                self.held = Some((snapshot.state, snapshot.revision));
            }
            StreamMessage::Change(change) => {
                if let Some((directory, revision)) = &mut self.held
                    && change.revision > *revision
                {
                    directory.apply(change.change);
                    *revision = change.revision;
                }
            }
        }
    }

    fn directory(&self) -> Option<&Directory> {
        self.held.as_ref().map(|(directory, _)| directory)
    }

    fn names(&self) -> impl Iterator<Item = &FactoryName> {
        let factories = self.directory().into_iter().flat_map(|it| &it.factories);
        factories.map(|factory| &factory.name)
    }

    fn has_a_switch(&self) -> bool {
        self.names().count() > 1
    }

    fn factory_of(&self, project: &ProjectName) -> Option<FactoryName> {
        let mut projects = self.directory()?.projects.iter();
        let project = projects.find(|it| it.name == *project)?;
        Some(project.factory.clone())
    }

    /// The projects of `factory`, by name.
    fn projects_of(&self, factory: &FactoryName) -> impl Iterator<Item = &ProjectName> {
        let directory = self.directory().into_iter();
        let projects = directory.flat_map(move |it| it.projects_of(factory));
        projects.map(|project| &project.name)
    }

    /// Every project that a line of the switch counts, or none while there is no switch.
    fn tells_of(&self) -> BTreeSet<ProjectName> {
        let names = self.names().filter(|_| self.has_a_switch());
        names.flat_map(|it| self.projects_of(it)).cloned().collect()
    }

    fn within(&self) -> Within {
        match &self.chosen {
            None => Within::Everything,
            Some(factory) => {
                let projects = self.projects_of(factory).cloned();
                Within::Projects(projects.collect::<BTreeSet<_>>())
            }
        }
    }

    /// The first project of the chosen factory, where work starts that I start nowhere else.
    pub fn first_project(&self) -> Option<ProjectName> {
        self.projects_of(self.chosen.as_ref()?).next().cloned()
    }

    /// The switch, while `waiting` needs me, or none when there are no two factories to choose between.
    pub fn view(&self, waiting: &Waiting) -> Option<SwitchView> {
        if !self.has_a_switch() {
            return None;
        }
        let need_me = |factory: &FactoryName| -> usize {
            let projects = self.projects_of(factory);
            projects.filter_map(|it| waiting.in_projects.get(it)).sum()
        };
        let all = FactoryLine {
            factory: None,
            need_me: waiting.everywhere,
            is_chosen: self.chosen.is_none(),
        };
        let each = self.names().map(|name| FactoryLine {
            factory: Some(name.clone()),
            need_me: need_me(name),
            is_chosen: self.chosen.as_ref() == Some(name),
        });
        let lines: Vec<FactoryLine> = std::iter::once(all).chain(each).collect();
        let others = lines.iter().skip(1).filter(|line| !line.is_chosen);
        Some(SwitchView {
            another_needs_me: self.chosen.is_some()
                && others.map(|it| it.need_me).sum::<usize>() > 0,
            chosen: self.chosen.clone(),
            lines,
        })
    }

    /// What the palette has of the switch: a line for each factory, and one for all, without the chosen one.
    pub fn offers(&self) -> Vec<Offer<FactoriesCommand>> {
        if !self.has_a_switch() {
            return Vec::new();
        }
        let all_and_each = std::iter::once(None).chain(self.names().map(Some));
        all_and_each
            .filter(|factory| *factory != self.chosen.as_ref())
            .map(|factory| {
                let name = factory.map_or("all", FactoryName::as_str);
                Offer {
                    id: match factory {
                        Some(name) => format!("factory:{name}"),
                        None => "every-factory".to_owned(),
                    },
                    under: "Commands",
                    kind: Some(Kind::Acts),
                    symbol: Some(Symbol::Workspace),
                    title: format!("Factory: {name}"),
                    beside: String::new(),
                    right: String::new(),
                    mark: None,
                    words: "switch".to_owned(),
                    command: FactoriesCommand::Choose {
                        factory: factory.cloned(),
                    },
                    then: Then::Closes,
                }
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use komrade_control_api::{Change, RunId, Snapshot};
    use komrade_fleet_client::{Factory, Mesh, Project};

    use super::*;

    fn factory(name: &str) -> Factory {
        Factory {
            name: name.parse().unwrap(),
            aliases: Vec::new(),
            hub: "here".parse().unwrap(),
        }
    }

    fn project(name: &str, factory: &str) -> Project {
        Project {
            name: name.parse().unwrap(),
            factory: factory.parse().unwrap(),
            aliases: Vec::new(),
            repositories: Vec::new(),
            default_repositories: Vec::new(),
            codes: BTreeMap::new(),
            directory: None,
        }
    }

    fn fleet(factories: &[&str], projects: &[(&str, &str)]) -> FactoriesInput {
        FactoriesInput::Fleet(StreamMessage::Snapshot(Snapshot {
            run: RunId::from_random_bits(1),
            revision: Revision::new(1),
            state: Directory {
                this_machine: "here".parse().unwrap(),
                me: "tom".parse().unwrap(),
                machines: Vec::new(),
                factories: factories.iter().map(|it| factory(it)).collect(),
                projects: projects.iter().map(|(it, of)| project(it, of)).collect(),
                mesh: Mesh::Local,
            },
        }))
    }

    fn changed(revision: u64, change: DirectoryChange) -> FactoriesInput {
        FactoriesInput::Fleet(StreamMessage::Change(Change {
            revision: Revision::new(revision),
            change,
        }))
    }

    fn two() -> Factories {
        let mut factories = Factories::default();
        let projects = [
            ("gadgets", "acme"),
            ("notes", "acme"),
            ("bench", "workshop"),
        ];
        assert_eq!(
            factories.handle(fleet(&["acme", "workshop"], &projects)),
            [tells_of(&["gadgets", "notes", "bench"])]
        );
        factories
    }

    fn choose(factories: &mut Factories, factory: Option<&str>) -> Vec<FactoriesEvent> {
        let factory = factory.map(|it| it.parse().unwrap());
        factories.handle(FactoriesInput::Command(FactoriesCommand::Choose {
            factory,
        }))
    }

    fn list(projects: &[&str]) -> FactoriesEvent {
        let projects = projects.iter().map(|it| it.parse().unwrap());
        FactoriesEvent::ListWithin(Within::Projects(projects.collect()))
    }

    fn tells_of(projects: &[&str]) -> FactoriesEvent {
        let projects = projects.iter().map(|it| it.parse().unwrap());
        FactoriesEvent::TellsOf(projects.collect())
    }

    fn chosen(factories: &Factories) -> Option<String> {
        let view = factories.view(&Waiting::default()).expect("a switch");
        view.chosen.map(|it| it.to_string())
    }

    #[test]
    fn it_starts_on_all_factories_and_a_chosen_one_lists_its_projects_alone() {
        let mut factories = two();
        assert_eq!(chosen(&factories), None);
        assert_eq!(factories.first_project(), None);

        let acme = choose(&mut factories, Some("acme"));
        assert_eq!(acme, [list(&["gadgets", "notes"])]);
        let first = factories.first_project().map(|it| it.to_string());
        assert_eq!(first.as_deref(), Some("gadgets"));
        assert_eq!(choose(&mut factories, Some("acme")), []);

        let all = choose(&mut factories, None);
        assert_eq!(all, [FactoriesEvent::ListWithin(Within::Everything)]);
    }

    #[test]
    fn with_one_factory_or_none_there_is_no_switch() {
        let mut factories = Factories::default();
        assert_eq!(factories.view(&Waiting::default()), None);
        factories.handle(fleet(&["acme"], &[("gadgets", "acme")]));
        assert_eq!(factories.view(&Waiting::default()), None);
        assert_eq!(factories.offers(), []);
        assert_eq!(choose(&mut factories, Some("acme")), []);
    }

    #[test]
    fn each_line_says_how_many_need_me_and_the_dot_is_for_another_factory() {
        let mut factories = two();
        let waiting = Waiting {
            everywhere: 6,
            in_projects: BTreeMap::from([
                ("gadgets".parse().unwrap(), 2),
                ("notes".parse().unwrap(), 1),
            ]),
        };
        let shown = |factories: &Factories| {
            let view = factories.view(&waiting).expect("a switch");
            let lines = view.lines.iter();
            let need_me: Vec<_> = lines
                .map(|it| (called(it.factory.as_ref()).to_owned(), it.need_me))
                .collect();
            (view.another_needs_me, need_me)
        };
        let lines = [("All factories", 6), ("acme", 3), ("workshop", 0)];
        let lines = lines.map(|(name, need_me)| (name.to_owned(), need_me));
        assert_eq!(shown(&factories), (false, lines.to_vec()));

        choose(&mut factories, Some("workshop"));
        assert!(shown(&factories).0);
        choose(&mut factories, Some("acme"));
        assert!(
            !shown(&factories).0,
            "what is of no factory is no other one"
        );
    }

    #[test]
    fn going_to_something_of_another_factory_switches_there_and_to_all_for_what_is_of_none() {
        let mut factories = two();
        let go = |factories: &mut Factories, project: Option<&str>| {
            let project = project.map(|it| it.parse().unwrap());
            factories.handle(FactoriesInput::WentOutside { project })
        };
        choose(&mut factories, Some("acme"));
        assert_eq!(go(&mut factories, Some("bench")), [list(&["bench"])]);
        assert_eq!(chosen(&factories).as_deref(), Some("workshop"));
        // The inbox lists everything already.
        assert_eq!(go(&mut factories, None), []);
        assert_eq!(chosen(&factories), None);
    }

    #[test]
    fn the_list_follows_the_fleet_and_a_factory_that_is_gone_is_not_chosen() {
        let mut factories = two();
        choose(&mut factories, Some("workshop"));
        let project = project("shed", "workshop");
        let joins = DirectoryChange::ProjectChanged { project };
        let events = factories.handle(changed(2, joins.clone()));
        let every_one = tells_of(&["gadgets", "notes", "bench", "shed"]);
        assert_eq!(events, [every_one, list(&["bench", "shed"])]);
        assert_eq!(factories.handle(changed(2, joins)), []);

        let name = "workshop".parse().unwrap();
        let gone = factories.handle(changed(3, DirectoryChange::FactoryRemoved { name }));
        let everything = FactoriesEvent::ListWithin(Within::Everything);
        assert_eq!(gone, [tells_of(&[]), everything, FactoriesEvent::Gone]);
    }

    #[test]
    fn the_palette_has_every_factory_but_the_chosen_one() {
        let mut factories = two();
        let titles = |factories: &Factories| -> Vec<String> {
            let offers = factories.offers().into_iter();
            offers.map(|offer| offer.title).collect()
        };
        assert_eq!(titles(&factories), ["Factory: acme", "Factory: workshop"]);
        choose(&mut factories, Some("acme"));
        assert_eq!(titles(&factories), ["Factory: all", "Factory: workshop"]);
    }
}
