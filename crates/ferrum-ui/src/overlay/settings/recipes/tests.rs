//! The recipes and the recent projects, used as a person does.

use super::super::tests::{ENTER, User};
use super::*;
use crate::edit::settings::SettingsNews;
use crate::overlay::Reply;

const SHOP: ProjectId = ProjectId(ferrum_proto::Uuid::from_u128(1));
const BLOG: ProjectId = ProjectId(ferrum_proto::Uuid::from_u128(2));

pub(in super::super) fn model() -> Model {
    let project = |id, name: &str, roots: &[&str]| ProjectEntry {
        id,
        name: name.to_owned(),
        color: ferrum_render::Rgb::new(1, 2, 3),
        icon: None,
        roots: roots.iter().map(|root| (*root).to_owned()).collect(),
        sessions: Vec::new(),
    };
    let projects = vec![
        project(SHOP, "shop", &["/src/front", "/src/back"]),
        project(BLOG, "blog", &["/blog"]),
    ];
    Model { projects, is_connected: true, ..Model::default() }
}

fn start(name: &str) -> StoredStart {
    StoredStart {
        name: Text::new(name),
        profile: None,
        root: 0,
        subdir: Some(Text::new("api")),
        command: None,
    }
}

fn recipe(starts: &[StoredStart]) -> StoredRecipe {
    let sessions = List::new(starts.to_vec()).unwrap();
    StoredRecipe { sessions, arrangement: Arrangement::Single }
}

fn user(model: &Model) -> User {
    let mut user = User::new(&ferrum_config::Settings::default());
    user.panel.follow(model);
    user.section(Section::Projects);
    user
}

/// The recipe page of `SHOP`, which has `stored`.
fn page(stored: Option<StoredRecipe>) -> User {
    let mut user = user(&model());
    let _keep = user.act(Id::EditRecipe(SHOP));
    assert_eq!(user.requests(), [SettingsRequest::ReadRecipe(SHOP)]);
    assert!(user.says(text::RECIPE_READING) && !user.panel.order.contains(&Id::AddStart));
    tell(&mut user, SHOP, stored);
    user
}

fn tell(user: &mut User, project: ProjectId, recipe: Option<StoredRecipe>) {
    user.panel.news(SettingsNews::Recipe(project, recipe));
    user.relayout();
}

fn asked(user: &mut User) -> RecipeEdit {
    let mut requests = user.requests();
    assert_eq!(requests.len(), 1);
    let Some(SettingsRequest::SetRecipe(edit)) = requests.pop() else { panic!("no recipe") };
    *edit
}

#[test]
fn a_recipe_is_written_session_by_session() {
    let mut user = page(None);
    assert!(user.says(text::RECIPE_NONE));
    let _keep = user.act(Id::AddStart);
    let added = asked(&mut user);
    let first = StoredStart { subdir: None, ..start("front") };
    assert_eq!((added.project, added.was, &added.recipe), (SHOP, None, &Some(recipe(&[first]))));
    user.typed("web");
    let _keep = user.press(ENTER);
    let named = asked(&mut user);
    assert_eq!(named.was, added.recipe, "changed from what the last one made");
    let _keep = user.act(Id::Field(Place::Start(0, 2)));
    user.typed("../..");
    let _keep = user.press(ENTER);
    assert_eq!(user.panel.refused.as_ref().map(|(_, why)| why.as_str()), Some(text::NOT_BELOW));
    assert_eq!(user.requests(), []);
    let _given_up = user.press(super::super::tests::ESC);
    let _keep = user.act(Id::NextRoot(0));
    let _keep = asked(&mut user);
    let _keep = user.act(Id::Arrange(Arrangement::SideBySide));
    let web = StoredStart { subdir: None, root: 1, ..start("web") };
    let arranged = asked(&mut user).recipe.unwrap();
    assert_eq!(
        (arranged.sessions.as_slice(), arranged.arrangement),
        (&[web][..], Arrangement::SideBySide)
    );
    let _once = user.act(Id::RemoveStart(0));
    assert_eq!(user.requests(), [], "asked again first");
    let _twice = user.act(Id::RemoveStart(0));
    assert_eq!(asked(&mut user).recipe, None, "no session is left: no recipe");
}

/// Another window was first, or the daemon refused it: what is stored is shown, and said. An
/// answer to an older change does not take the newer one back.
#[test]
fn the_page_ends_with_the_recipe_that_is_stored() {
    let mut user = page(Some(recipe(&[start("a"), start("b")])));
    let _keep = user.act(Id::NextRoot(0));
    let first = asked(&mut user).recipe;
    let _keep = user.act(Id::NextRoot(1));
    let second = asked(&mut user).recipe;
    tell(&mut user, SHOP, first);
    assert_eq!(user.panel.projects.recipe.recipe, second);
    tell(&mut user, SHOP, second);
    assert!(!user.says(text::RECIPE_CHANGED));
    let _keep = user.act(Id::NextRoot(0));
    let _once = user.act(Id::RemoveStart(1));
    let theirs = Some(recipe(&[start("theirs"), start("b2")]));
    tell(&mut user, BLOG, None);
    tell(&mut user, SHOP, theirs.clone());
    assert_eq!(user.panel.projects.recipe.recipe, theirs);
    assert_eq!(user.panel.news.as_ref().map(|(news, _)| news.as_str()), Some(text::RECIPE_CHANGED));
    user.requests();
    let _once = user.act(Id::RemoveStart(1));
    assert_eq!(user.requests(), [], "the session that was asked about is another one");
}

/// The answers to a page that was left do not stand for the one opened after it.
#[test]
fn a_page_opened_again_waits_for_its_own_answer() {
    let mut user = user(&model());
    let _keep = user.act(Id::EditRecipe(SHOP));
    let _keep = user.act(Id::Back);
    let _keep = user.act(Id::EditRecipe(SHOP));
    tell(&mut user, SHOP, Some(recipe(&[start("old")])));
    assert!(user.says(text::RECIPE_READING));
    tell(&mut user, SHOP, None);
    assert!(user.says(text::RECIPE_NONE));
}

#[test]
fn a_recipe_without_its_project_or_daemon_is_not_shown() {
    let gone = Model { projects: model().projects.split_off(1), ..model() };
    for model in [gone, Model { is_connected: false, ..model() }] {
        let mut user = page(Some(recipe(&[start("a")])));
        user.panel.follow(&model);
        assert_eq!(user.panel.page, Page::Section(Section::Projects));
    }
    let mut user = user(&model());
    let _keep = user.act(Id::EditRecipe(SHOP));
    user.panel.news(SettingsNews::DaemonTooOld);
    assert_eq!(user.panel.page, Page::Section(Section::Projects));
    assert_eq!(user.panel.news.as_ref().map(|(news, _)| news.as_str()), Some(text::DAEMON_TOO_OLD));
}

#[test]
fn a_recent_project_is_one_click_away() {
    let mut user = user(&model());
    assert!(user.says(text::NO_RECENT));
    let gone = ProjectId(ferrum_proto::Uuid::from_u128(9));
    user.panel.news(SettingsNews::Recent(vec![BLOG, gone, SHOP]));
    user.relayout();
    let recent: Vec<Id> =
        user.panel.order.iter().copied().filter(|id| matches!(id, Id::Recent(_))).collect();
    assert_eq!(recent, [Id::Recent(BLOG), Id::Recent(SHOP)], "the newest first");
    assert!(matches!(user.act(Id::Recent(SHOP)), Reply::Close));
    assert_eq!(user.out, [Action::EditProject(SHOP, ProjectEdit::Show)]);
}

#[test]
fn a_name_over_the_limit_is_refused_in_its_field() {
    let mut user = page(Some(recipe(&[start("web")])));
    user.panel.settings.projects.limits.max_name_chars =
        ferrum_config::MaxNameChars::new(16).unwrap();
    let _keep = user.act(Id::Field(Place::Start(0, 0)));
    user.typed(&"x".repeat(17));
    let _keep = user.press(ENTER);
    let why = user.panel.refused.as_ref().map(|(_, why)| why.clone());
    assert_eq!(why, Some(text::NAME_TOO_LONG.replace(text::A, "16")));
    assert_eq!(user.requests(), []);
}

/// A name that is too long since the limit was lowered can be made shorter, not longer.
#[test]
fn a_name_over_the_limit_can_be_shortened() {
    for (length, is_taken) in [(20, true), (31, false)] {
        let mut user = page(Some(recipe(&[start(&"x".repeat(30))])));
        user.panel.settings.projects.limits.max_name_chars =
            ferrum_config::MaxNameChars::new(16).unwrap();
        let _keep = user.act(Id::Field(Place::Start(0, 0)));
        user.typed(&"y".repeat(length));
        let _keep = user.press(ENTER);
        assert_eq!(user.panel.refused.is_none(), is_taken, "{length}");
        assert_eq!(user.requests().len(), usize::from(is_taken), "{length}");
    }
}

/// The name that *Add* gives is that of the folder, as much of it as a name may have.
#[test]
fn an_added_session_has_a_name_within_the_limit() {
    let mut model = model();
    model.projects[0].roots = vec![format!("/src/{}", "x".repeat(40))];
    let mut user = user(&model);
    user.panel.settings.projects.limits.max_name_chars =
        ferrum_config::MaxNameChars::new(16).unwrap();
    let _keep = user.act(Id::EditRecipe(SHOP));
    let _read = user.requests();
    tell(&mut user, SHOP, None);
    let _keep = user.act(Id::AddStart);
    let added = asked(&mut user).recipe.unwrap();
    assert_eq!(added.sessions.as_slice()[0].name.as_str(), "x".repeat(16));
}
