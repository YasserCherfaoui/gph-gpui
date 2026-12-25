use gpui::{actions, App, KeyBinding, Menu, MenuItem};

actions!(
    gph,
    [
        NewNote,
        DailyNote,
        OpenVault,
        SaveNote,
        ExportHtml,
        FindInNote,
        ToggleLeft,
        ToggleRight,
        OpenCommandPalette,
        OpenGraph,
        OpenSettings,
        Quit,
    ]
);

/// Install the native OS application menu bar (`Graphene`, `File`, `Edit`, `View`).
pub fn install_app_menus(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("cmd-n", NewNote, None),
        KeyBinding::new("cmd-d", DailyNote, None),
        KeyBinding::new("cmd-s", SaveNote, None),
        KeyBinding::new("cmd-f", FindInNote, None),
        KeyBinding::new("cmd-p", OpenCommandPalette, None),
        KeyBinding::new("cmd-q", Quit, None),
    ]);
    cx.set_menus(vec![
        Menu::new("Graphene").items(vec![
            MenuItem::action("Command Palette…", OpenCommandPalette),
            MenuItem::action("Graph View", OpenGraph),
            MenuItem::separator(),
            MenuItem::action("Settings…", OpenSettings),
            MenuItem::separator(),
            MenuItem::action("Quit Graphene", Quit),
        ]),
        Menu::new("File").items(vec![
            MenuItem::action("New Note", NewNote),
            MenuItem::action("Open Daily Note", DailyNote),
            MenuItem::separator(),
            MenuItem::action("Open Vault…", OpenVault),
            MenuItem::separator(),
            MenuItem::action("Save", SaveNote),
            MenuItem::action("Export Note as HTML…", ExportHtml),
        ]),
        Menu::new("Edit").items(vec![MenuItem::action("Find in Note…", FindInNote)]),
        Menu::new("View").items(vec![
            MenuItem::action("Toggle Left Sidebar", ToggleLeft),
            MenuItem::action("Toggle Right Panel", ToggleRight),
            MenuItem::separator(),
            MenuItem::action("Graph View", OpenGraph),
        ]),
    ]);
}
