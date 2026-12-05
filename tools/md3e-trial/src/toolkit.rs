//! The toolkit's own widgets (`anti-webui-widgets`) that MinkaDE apps draw beside md3e's, in the
//! toolkit's theme (in the Proustite palette, `proustite::widget_theme()`, as the apps install
//! it): the fields of MinkaSyu's browse and installed tabs, and a menu built as MinkaShell's tray
//! builds an item's (`tray_menu` in anti-webui-wayland-shell). `--shot toolkit` takes the page with
//! the menu open, and the first field with the focus, as the browse tab gives it.
//!
//! This page is not part of the showcase copied into `pages/`.

use crate::pages::{row, section};
use anti_webui::prelude::*;
use anti_webui_md3e::components::icon_button;
use anti_webui_md3e::icons;
use std::cell::Cell;

thread_local! {
    static SHOT: Cell<Option<(Signal<bool>, NodeRef)>> = const { Cell::new(None) };
}

pub fn page() -> Div {
    let (open, search) = (signal(false), node_ref());
    SHOT.set(Some((open, search)));
    let field = |hint: &str| text_field(signal(String::new())).placeholder(hint).w(320.0_f32);
    let entries = vec![
        menu_item("Show window").into(),
        menu_item("Do not disturb").checked_when(|| true).into(),
        menu_separator(),
        menu_item("Settings").shortcut("Ctrl+,").into(),
        menu_item("Sign out").disabled_when(|| true).into(),
        submenu("Status", vec![menu_item("Online").into()]),
        menu_separator(),
        menu_item("Quit").into(),
    ];
    // Its second row is lit each time it opens, as the pointer on it lights it.
    let lit = MenuParts::new().surface(|surface, state| {
        state.light(1);
        surface
    });
    let tray = icon_button(icons::WIDGETS)
        .on_click(move |_| open.update(|v| *v = !*v))
        .child(styled_menu(move || open.get(), move || open.set(false), entries, lit));
    div()
        .flex()
        .flex_col()
        .gap(28.0_f32)
        .child(
            section("Text fields (MinkaSyu)").child(
                row()
                    .child(field("Search name or description…").node_ref(search))
                    .child(field("Filter installed packages…")),
            ),
        )
        .child(section("A tray menu (MinkaShell)").child(row().child(tray)))
}

/// Opens the menu, then gives the search field the focus, which the menu took when it opened.
pub fn open(ui: &mut anti_webui::core::Ui) {
    let Some((menu, search)) = SHOT.get() else {
        return;
    };
    menu.set(true);
    ui.update();
    search.focus();
    ui.update();
}
