use gpui::{actions, App, Menu, MenuItem};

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
