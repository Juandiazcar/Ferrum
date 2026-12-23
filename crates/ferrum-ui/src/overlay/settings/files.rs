//! The rows of the settings that are no setting: buttons, and files to import or export.

use std::path::PathBuf;

use crate::action::{Action, Command};
use crate::edit::PickPurpose;
use crate::edit::settings::{Act, SettingsRequest};
use crate::overlay::{Ctx, Reply};
use crate::strings;
use crate::strings::settings::{self as text, Kind};
use crate::text_input::{Cap, InputId, TextInput};

use super::{FIELD_BYTES, Place, SettingsPanel};

impl SettingsPanel {
    pub(super) fn act_of(place: Place) -> Option<Act> {
        match Self::setting(place)?.kind {
            Kind::Button(act) | Kind::File(act, _) => Some(act),
            _ => None,
        }
    }

    /// The path in the field of the row `place`.
    pub(super) fn path_of(&self, place: Place) -> PathBuf {
        PathBuf::from(self.shown(place).trim())
    }

    /// The button of the row `place` was pressed.
    pub(super) fn button(&mut self, place: Place, ctx: &mut Ctx<'_>) -> Reply {
        let Some(act) = Self::act_of(place) else { return Reply::Keep };
        let path = self.path_of(place);
        let request = match act {
            Act::Export => return Reply::Run(Command::ExportData),
            Act::Import => return Reply::Run(Command::ImportData),
            Act::ResetKeys => SettingsRequest::ResetKeys,
            Act::ImportTheme | Act::ImportKeys | Act::ExportKeys if !path.is_absolute() => {
                self.edit(place);
                self.refused = Some((place, text::NOT_ABSOLUTE.to_owned()));
                return Reply::Keep;
            }
            Act::ImportTheme => SettingsRequest::ImportTheme(path),
            Act::ImportKeys => SettingsRequest::ImportKeys(path),
            Act::ExportKeys => SettingsRequest::ExportKeys(path),
            Act::OpenLog
            | Act::CopyDiagnostics
            | Act::OpenConfigFolder
            | Act::CheckUpdates
            | Act::OpenNotices => SettingsRequest::Open(act),
        };
        self.refused = None;
        ctx.out.push(Action::Settings(request));
        Reply::Keep
    }

    /// Opens the picker for the path of the row `place`.
    pub(super) fn browse(&mut self, place: Place, ctx: &mut Ctx<'_>) {
        self.edit(place);
        let Some(input) = self.editing.as_ref().map(|editing| editing.input.id()) else { return };
        let purpose = match Self::act_of(place) {
            Some(Act::ImportTheme) => PickPurpose::ThemeFile(input),
            Some(Act::ImportKeys) => PickPurpose::KeysFile(input),
            Some(Act::ExportKeys) => PickPurpose::KeysFolder(input),
            _ => return,
        };
        ctx.out.push(Action::PickFolders(purpose));
    }

    /// The path picked for the field `asked`.
    pub(in crate::overlay) fn picked(&mut self, asked: InputId, paths: &[PathBuf]) {
        let Some(editing) = self.editing.as_mut().filter(|e| e.input.id() == asked) else { return };
        let Some(path) = paths.first() else { return };
        self.refused = match path.to_str() {
            Some(path) => {
                editing.input = TextInput::with_cap(path, Cap::Bytes(FIELD_BYTES));
                None
            }
            None => Some((editing.place, strings::NOT_USABLE.to_owned())),
        };
    }

    /// The picker for the field `asked` gave no answer.
    pub(in crate::overlay) fn picker_failed(&mut self, asked: InputId) {
        if let Some(editing) = self.editing.as_ref().filter(|e| e.input.id() == asked) {
            self.refused = Some((editing.place, text::TYPE_PATH.to_owned()));
        }
    }
}
