use ferrum_testkit::temp::TempDir;

use super::*;
use crate::import_themes;

fn theme(name: &str) -> Theme {
    let kitty = include_str!("../../../../../fixtures/themes/kitty.conf");
    let mut theme = import_themes("kitty.conf", kitty.as_bytes()).unwrap().remove(0);
    name.clone_into(&mut theme.meta.name);
    theme
}

#[test]
fn an_added_theme_is_listed_under_its_own_or_a_free_name() {
    let dir = TempDir::new("themes").unwrap();
    let dir = dir.path().join("themes");
    assert!(user_themes(&dir).is_empty(), "no directory yet");
    let mut other = theme("Nord");
    assert_eq!(add_user_theme(&dir, theme("Nord"), &["Nord"]).unwrap(), "Nord 2");
    assert_eq!(add_user_theme(&dir, theme("Nord"), &["Nord"]).unwrap(), "Nord 2", "once");
    other.colors.cursor = crate::Rgb { r: 1, g: 2, b: 3 };
    assert_eq!(add_user_theme(&dir, other, &["Nord"]).unwrap(), "Nord 3");
    assert_eq!(add_user_theme(&dir, theme("con"), &[]).unwrap(), "con");
    let names: Vec<_> = user_themes(&dir).into_iter().map(|theme| theme.meta.name).collect();
    assert_eq!(names, ["con", "Nord 2", "Nord 3"]);
    assert!(dir.join("imported-con.toml").is_file(), "no name Windows reserves");
}

#[test]
fn names_never_leave_the_directory_and_never_replace_a_file() {
    let dir = TempDir::new("themes").unwrap();
    let hostile = "../../x/\\:é";
    assert_eq!(add_user_theme(dir.path(), theme(hostile), &[]).unwrap(), hostile);
    let mut same_slug = theme("../../x/\\:è");
    same_slug.colors.cursor = crate::Rgb { r: 1, g: 2, b: 3 };
    add_user_theme(dir.path(), same_slug, &[]).unwrap();
    fs::write(dir.path().join("broken.toml"), "nothing").unwrap();
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 3);
    assert_eq!(user_themes(dir.path()).len(), 2);
}

/// Opening a pipe waits for somebody who writes into it, and the settings with it.
#[cfg(unix)]
#[test]
#[cfg_attr(miri, ignore = "Miri starts no process (mkfifo)")]
fn a_pipe_among_the_themes_is_left_out() {
    let dir = TempDir::new("themes").unwrap();
    add_user_theme(dir.path(), theme("Mine"), &[]).unwrap();
    let pipe = dir.path().join("a.toml");
    assert!(std::process::Command::new("mkfifo").arg(&pipe).status().unwrap().success());
    let (sender, receiver) = std::sync::mpsc::channel();
    let path = dir.path().to_owned();
    let _reader = std::thread::spawn(move || sender.send(user_themes(&path).len()));
    let found = receiver.recv_timeout(std::time::Duration::from_secs(10));
    assert_eq!(found, Ok(1), "the listing waits for the pipe");
    let refused = store::open_regular(&pipe).unwrap_err();
    assert_eq!(refused.kind(), std::io::ErrorKind::InvalidInput);
}

/// `docs/00` §5: dark themes only, also for a file the user put there.
#[test]
fn a_light_theme_is_left_out_of_the_list() {
    let dir = TempDir::new("themes").unwrap();
    let mut light = theme("Light");
    std::mem::swap(&mut light.colors.foreground, &mut light.colors.background);
    add_user_theme(dir.path(), light, &[]).unwrap();
    add_user_theme(dir.path(), theme("Dark"), &[]).unwrap();
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 2, "both are there");
    let names: Vec<_> = user_themes(dir.path()).into_iter().map(|theme| theme.meta.name).collect();
    assert_eq!(names, ["Dark"]);
}

#[test]
fn themes_are_listed_by_name_whatever_their_files_are_called() {
    let dir = TempDir::new("themes").unwrap();
    for (name, file) in [("Zed", "1.toml"), ("alpha", "2.toml"), ("Beta", "3.toml")] {
        add_user_theme(dir.path(), theme(name), &[]).unwrap();
        let stored = dir.path().join(format!("imported-{}.toml", name.to_lowercase()));
        fs::rename(stored, dir.path().join(file)).unwrap();
    }
    let names: Vec<_> = user_themes(dir.path()).into_iter().map(|theme| theme.meta.name).collect();
    assert_eq!(names, ["alpha", "Beta", "Zed"]);
}

/// Names equal but for case are in the order of their files; of one name the first file counts.
#[test]
fn themes_of_one_name_are_in_the_order_of_their_files() {
    let dir = TempDir::new("themes").unwrap();
    let files = [("3", "BETA"), ("1", "beta"), ("4", "alpha"), ("2", "Beta"), ("5", "beta")];
    for (file, name) in files {
        let mut theme = theme(name);
        theme.meta.author = Some(file.to_owned());
        store::save(&dir.path().join(format!("{file}.toml")), &theme, &THEME_SCHEMA).unwrap();
    }
    let listed: Vec<_> =
        user_themes(dir.path()).into_iter().filter_map(|theme| theme.meta.author).collect();
    assert_eq!(listed, ["4", "1", "2", "3"]);
}
