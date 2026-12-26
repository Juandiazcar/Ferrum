//! The settings while the app runs (WP-13, `docs/09` §8 "changes apply live"): a change is in
//! force at once, then the IPC thread stores it (`ipc::settings`) and the daemon reads the file
//! again (protocol 1.7). An import that replaced the files goes the same way.

use std::path::{Path, PathBuf};

use ferrum_config::{ActionName, Change, Keybindings, Rebind, Settings, Theme as ThemeFile};
use ferrum_platform::Dirs;
use ferrum_proto::{ClientMessage, SETTINGS_MINOR, SessionId};
use ferrum_render::Antialias;
use ferrum_ui::edit::settings::{Act, RecipeEdit, SettingsNews, SettingsRequest};
use ferrum_ui::{Notice, SettingsChange, Theme};

use super::{App, MIB, panes, startup};
use crate::ipc::{DeskChore, Files, MeterSetting, SettingsAnswer, SettingsChore, Shown};
use crate::pick::Task;
use crate::state::Naming;

/// The notices of what Ferrum includes: beside the program, else in the repository.
const NOTICES_FILE: &str = "THIRD_PARTY.md";
const NOTICES_URL: &str = concat!(env!("CARGO_PKG_REPOSITORY"), "/blob/main/THIRD_PARTY.md");

/// Where the settings' files are.
#[derive(Debug, Clone)]
pub(super) struct Places {
    /// Settings, shortcuts and themes.
    config: PathBuf,
    /// The log.
    log: PathBuf,
    /// The window's size, place and projects.
    window_state: PathBuf,
    /// Where the updater keeps its folder.
    pub(super) state: PathBuf,
    /// Where pasted images go unless a setting says otherwise.
    clips: PathBuf,
}

impl Places {
    pub(super) fn of(dirs: &Dirs) -> Self {
        Self {
            config: dirs.config.clone(),
            log: dirs.state.join(crate::logging::LOG_FILE),
            window_state: dirs.state.join(ferrum_config::WINDOW_STATE_FILE),
            state: dirs.state.clone(),
            clips: dirs.runtime.join(ferrum_platform::clips::CLIPS_DIR),
        }
    }

    /// The file of the window's state.
    pub(super) fn window_state(&self) -> &Path {
        &self.window_state
    }

    /// Where pasted images are saved (`docs/09` §5).
    pub(super) fn clips_dir(&self, settings: &Settings) -> PathBuf {
        settings.terminal.clips_dir.clone().unwrap_or_else(|| self.clips.clone())
    }
}

/// What a settings change waits for.
#[derive(Debug, Default)]
pub(super) struct Settling {
    /// The daemon has to read the settings once it is connected.
    owes_daemon: bool,
    /// The titlebar's style changed: the window is made again.
    pub(super) needs_window: bool,
    /// Chores under way that answer with the files.
    pub(super) pending: u32,
    /// What the files held at the last answer while chores are under way.
    pub(super) saved: Option<Box<(Settings, Keybindings)>>,
}

/// The window's theme for `file` and the settings' cursor color.
pub(super) fn theme(file: &ThemeFile, settings: &Settings) -> Theme {
    Theme::from_config(file, settings.appearance.cursor_color)
}

/// The text antialiasing of the settings. `docs/02` §6: LCD text only over opaque backgrounds;
/// the window is opaque, and the renderer falls back to grayscale over a translucent backdrop.
pub(super) fn antialias(settings: &Settings) -> Antialias {
    if settings.appearance.lcd_text { Antialias::Lcd } else { Antialias::Grayscale }
}

/// Bytes of the glyph cache.
pub(super) fn glyph_cache(settings: &Settings) -> usize {
    usize::from(settings.performance.glyph_cache_mib.get()).saturating_mul(MIB)
}

/// Whether the memory is sampled for the status bar.
pub(super) fn meter(settings: &Settings) -> MeterSetting {
    if settings.window.status_bar.memory { MeterSetting::On } else { MeterSetting::Off }
}

impl App {
    /// Opens the settings.
    pub(super) fn open_settings(&mut self) {
        if let Some(window) = &mut self.window {
            window.view.open_settings(&self.settings, &self.keybindings, &mut self.actions);
        }
    }

    /// Opens the settings at the profile `session` started with.
    pub(super) fn edit_profile(&mut self, session: SessionId) {
        let name = self.profile_to_edit(session).map(str::to_owned);
        if let Some(window) = &mut self.window {
            let settings = (&self.settings, &self.keybindings);
            window.view.open_profile(settings, name.as_deref(), &mut self.actions);
        }
    }

    /// The profile `session` started with; not told (an older daemon), the default one.
    pub(super) fn profile_to_edit(&self, session: SessionId) -> Option<&str> {
        let default = self.settings.shells.default_profile.as_deref();
        self.state.profile_of(session).or(default)
    }

    /// Does what the settings pages ask.
    pub(super) fn settings_request(&mut self, request: SettingsRequest) {
        match request {
            SettingsRequest::Catalog => {
                let _asked = self.settings_chore(SettingsChore::Themes);
                self.find_installed();
                self.tell_recent();
            }
            SettingsRequest::Change(changes) => self.change_settings(changes),
            SettingsRequest::Rebind(changes) => self.rebind(changes),
            SettingsRequest::ResetKeys => {
                if self.settings_chore(SettingsChore::ResetKeys(self.keybindings.clone())) {
                    self.put_in_force(self.settings.clone(), Keybindings::default());
                }
            }
            SettingsRequest::ImportTheme(file) => {
                let _asked = self.settings_chore(SettingsChore::ImportTheme(file));
            }
            SettingsRequest::ImportKeys(file) => {
                let chore = SettingsChore::ImportKeys(self.keybindings.clone(), file);
                let _asked = self.settings_chore(chore);
            }
            SettingsRequest::ExportKeys(folder) => {
                let chore = SettingsChore::ExportKeys(folder, self.keybindings.clone());
                let _asked = self.settings_chore(chore);
            }
            SettingsRequest::ReadRecipe(project_id) => {
                self.recipe_request(&ClientMessage::GetRecipe { project_id });
            }
            SettingsRequest::SetRecipe(edit) => {
                let RecipeEdit { project: project_id, was, recipe } = *edit;
                self.recipe_request(&ClientMessage::SetRecipe { project_id, was, recipe });
            }
            SettingsRequest::Open(act) => self.open_act(act),
            _ => tracing::debug!("a settings request this version does not know"),
        }
    }

    /// Asks the daemon, which has the recipes; without a connection the page is left.
    fn recipe_request(&mut self, message: &ClientMessage) {
        match self.protocol_minor {
            Some(minor) if minor >= SETTINGS_MINOR => self.send(message),
            Some(_) => self.settings_news(&SettingsNews::DaemonTooOld),
            None => {}
        }
    }

    fn change_settings(&mut self, changes: Vec<Change>) {
        match self.settings.changed(&changes) {
            Ok(settings) => {
                if self.settings_chore(SettingsChore::Change(changes)) {
                    self.put_in_force(settings, self.keybindings.clone());
                }
            }
            // The page checks every value first; the file must never get one that is refused.
            Err(_) => self.taken_back(&SettingsNews::NotSaved),
        }
    }

    fn rebind(&mut self, changes: Vec<(ActionName, Rebind)>) {
        match self.keybindings.changed(&changes) {
            Ok(bindings) => {
                if self.settings_chore(SettingsChore::Rebind(self.keybindings.clone(), changes)) {
                    self.put_in_force(self.settings.clone(), bindings);
                }
            }
            Err(_) => self.taken_back(&SettingsNews::NotSaved),
        }
    }

    /// Asks the IPC thread for `chore`; `false` when it has too much to do, which the user is
    /// told. What a chore changes is put in force after this.
    fn settings_chore(&mut self, chore: SettingsChore) -> bool {
        let has_files = chore.has_files();
        if !self.ipc.desk(DeskChore::Settings(self.places.config.clone(), chore)) {
            self.taken_back(&SettingsNews::NotSaved);
            return false;
        }
        if has_files {
            self.settling.pending = self.settling.pending.saturating_add(1);
            if self.settling.saved.is_none() {
                let saved = (self.settings.clone(), self.keybindings.clone());
                self.settling.saved = Some(Box::new(saved));
            }
        }
        true
    }

    /// A change is not in force; the page showed it already.
    fn taken_back(&mut self, news: &SettingsNews) {
        self.each_window(&mut |app| {
            if let Some(window) = &mut app.window {
                window.view.refresh_settings(&app.settings, &app.keybindings);
            }
        });
        self.settings_news(news);
    }

    /// A chore left `files` on disk. They are the truth: they are in force once no change is
    /// under way (an older answer would take a newer change back), also what another program
    /// wrote there, and instead of a change that could not be stored.
    fn settle(&mut self, files: Files) {
        self.settling.pending = self.settling.pending.saturating_sub(1);
        let is_new = files.settings.is_some();
        if let Some(saved) = &mut self.settling.saved {
            let (settings, keys) = saved.as_mut();
            *settings = files.settings.unwrap_or_else(|| std::mem::take(settings));
            *keys = files.keys.unwrap_or_else(|| std::mem::take(keys));
        }
        if self.settling.pending == 0
            && let Some(saved) = self.settling.saved.take()
        {
            let (settings, bindings) = *saved;
            if settings != self.settings || bindings != self.keybindings {
                self.put_in_force(settings, bindings);
            }
        }
        if is_new {
            self.tell_daemon();
        }
    }

    /// Asks a helper process for the fonts and shells of this computer, for the page that shows
    /// them.
    pub(super) fn find_installed(&mut self) {
        if self.window.as_mut().is_some_and(|window| window.view.is_in_settings()) {
            let token = self.next_id();
            self.ipc.start_helper(token, Task::Installed);
        }
    }

    /// The files were replaced by an import: they are read again.
    pub(super) fn reload_settings(&mut self) {
        let _asked = self.settings_chore(SettingsChore::Reload);
    }

    /// The IPC thread did a chore of the settings.
    pub(super) fn settings_answer(&mut self, answer: SettingsAnswer) {
        match answer {
            SettingsAnswer::News(news) => self.settings_news(&news),
            SettingsAnswer::Files(files) => self.settle(*files),
            // Another one may have been chosen meanwhile.
            SettingsAnswer::Theme(file) if file.meta.name == self.settings.appearance.theme => {
                self.theme_file = *file;
                let settings = self.settings.clone();
                self.put_in_force(settings, self.keybindings.clone());
            }
            SettingsAnswer::Theme(_) => {}
        }
    }

    /// Tells the settings, in whichever window they are open.
    pub(super) fn settings_news(&mut self, news: &SettingsNews) {
        // Also with the settings closed.
        match news {
            SettingsNews::NotSaved => self.notify(&Notice::SettingsNotSaved),
            SettingsNews::ChangedElsewhere => self.notify(&Notice::SettingsChangedElsewhere),
            _ => {}
        }
        self.each_window(&mut |app| {
            if let Some(window) = &mut app.window {
                window.view.settings_news(news.clone());
                window.window.request_redraw();
            }
        });
    }

    /// The daemon reads the settings again: now, or when it is connected (`Welcome`).
    fn tell_daemon(&mut self) {
        self.settling.owes_daemon = true;
        self.settle_daemon();
    }

    /// Sends what [`Self::tell_daemon`] owes. A daemon too old for it reads the file when it
    /// starts.
    pub(super) fn settle_daemon(&mut self) {
        let Some(minor) = self.protocol_minor.filter(|_| self.link.is_some()) else { return };
        if std::mem::take(&mut self.settling.owes_daemon) && minor >= SETTINGS_MINOR {
            self.send(&ClientMessage::ReloadSettings);
        }
    }

    /// Goes on with `settings` and `bindings`: the fonts, the glyph cache, the names of
    /// sessions, the meter and the windows follow.
    fn put_in_force(&mut self, settings: Settings, bindings: Keybindings) {
        let before = std::mem::replace(&mut self.settings, settings);
        self.keybindings = bindings;
        self.change_theme_file(&before.appearance.theme);
        let after = &self.settings;
        let family = self.theme.fonts.family(&before.appearance).to_owned();
        self.theme = theme(&self.theme_file, after);
        self.glyphs.set_antialias(antialias(after));
        self.glyphs.set_ligatures(&after.appearance.ligature_fonts);
        if glyph_cache(&before) != glyph_cache(after) {
            self.glyphs.set_cache_bytes(glyph_cache(after));
        }
        if self.theme.fonts.family(&after.appearance) != family {
            self.ipc.scan_fonts();
        }
        self.clips_dir = self.places.clips_dir(after);
        self.state.set_naming(Naming::of(after, &self.default_shell));
        if before.projects.restore_last_layout != after.projects.restore_last_layout {
            self.restore = panes::Restore::of(after.projects.restore_last_layout);
        }
        self.ipc.set_meter(meter(after));
        if !after.window.status_bar.memory {
            self.extras.memory = None;
        }
        self.settling.needs_window |= before.window.titlebar != after.window.titlebar;
        self.each_window(&mut |app| app.apply_to_window(&before));
        if before.projects.recent_projects != self.settings.projects.recent_projects {
            self.tell_recent();
        }
    }

    /// Takes the theme the settings name, `before` being the one they named until now.
    fn change_theme_file(&mut self, before: &str) {
        let wanted = &self.settings.appearance.theme;
        if *wanted == self.theme_file.meta.name {
            return;
        }
        if let Some(file) = ferrum_ui::builtin_theme(wanted) {
            self.theme_file = file;
        } else if before != wanted {
            let chore = SettingsChore::FindTheme(wanted.clone());
            // The theme in force stays until it is found.
            let _asked = self.settings_chore(chore);
        }
    }

    fn apply_to_window(&mut self, before: &Settings) {
        let width = self.settings.appearance.sidebar_width;
        if before.appearance.sidebar_width != width {
            self.keep_sidebar(u32::from(width.get()));
        }
        let Some(window) = &mut self.window else { return };
        let (after, bindings) = (&self.settings, &self.keybindings);
        window.view.apply_settings(SettingsChange { before, after, bindings }, self.theme.clone());
        window.follow(after, bindings);
        if let Err(error) = window.view.prepare(&self.glyphs, &mut self.actions) {
            tracing::warn!(%error, "the window cannot be laid out");
        }
        window.window.request_redraw();
        self.refresh_model();
    }

    fn open_act(&mut self, act: Act) {
        let chore = match act {
            Act::OpenLog => DeskChore::Show(Shown::File(self.places.log.clone())),
            Act::OpenConfigFolder => DeskChore::Show(Shown::Folder(self.places.config.clone())),
            Act::CheckUpdates => return self.check_for_updates(),
            Act::OpenNotices => match startup::beside_program(NOTICES_FILE) {
                Some(file) => DeskChore::Show(Shown::File(file)),
                None => DeskChore::Open(NOTICES_URL.to_owned()),
            },
            Act::CopyDiagnostics => {
                let board = ferrum_platform::clipboard::Board::Clipboard;
                DeskChore::Write { board, text: self.diagnostics() }
            }
            _ => return,
        };
        let news = if !self.ipc.desk(chore) {
            SettingsNews::NotOpened
        } else if act == Act::CopyDiagnostics {
            SettingsNews::DiagnosticsCopied
        } else {
            return;
        };
        self.settings_news(&news);
    }

    /// What a problem report needs: versions and counts, no path, name or content (`docs/10`
    /// §4).
    fn diagnostics(&self) -> String {
        let minor = self.protocol_minor.map_or("none".to_owned(), |minor| format!("1.{minor}"));
        let scale = self.window.as_ref().map_or(1.0, |window| window.window.scale_factor());
        let memory = self
            .extras
            .memory
            .map_or("not measured".to_owned(), |bytes| format!("{} KiB", bytes / 1_024));
        format!(
            "Ferrum {}\nSystem: {} {}\nDaemon protocol: {minor}\nProjects: {}\nSessions: {}\n\
             Memory: {memory}\nGlyph cache: {} KiB\nDisplay scale: {scale}\n",
            env!("CARGO_PKG_VERSION"),
            std::env::consts::OS,
            std::env::consts::ARCH,
            self.state.project_ids().count(),
            self.state.session_count(),
            self.glyphs.cache_bytes() / 1_024,
        )
    }
}
