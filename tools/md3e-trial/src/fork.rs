//! What MinkaDE's fork of AntiWebUI adds to the Material 3 Expressive widgets, a section each.
//!
//! Two of the fork's changes have no section, for nothing on a page shows them: the public
//! `ensure_ready` (its test is `the_font_can_be_there_before_any_component`) and what a menu does
//! when it is opened again while it fades out: it takes the focus and lights what is selected
//! then (its tests are `a_typed_dropdown_opened_again_while_its_menu_fades_takes_the_keys` and
//! `a_typed_dropdown_closed_with_tab_and_opened_again_while_it_fades_opens_on_its_value`).
//! `--shot fork <file.png> --open` takes the page with the menu of a hundred items open, as Down
//! opens it from the keys. The lists of the autocomplete fields and the calendars of the date
//! fields open only from the pointer and the keys.
//!
//! This page is not part of the showcase copied into `pages/`.

use crate::pages::{row, section};
use anti_webui::prelude::*;
use anti_webui_md3e::components::{
    AutocompleteStyle, ButtonSize, ButtonStyle, ChipStyle, DateFieldStyle, DateFormat,
    DatePickerStyle, DrawerItemStyle, EnterTakes, Suggestion, TextFieldStyle, autocomplete_field,
    connected_button_group, date_field, dropdown_field, outlined_text_field, styled_drawer_item,
    styled_filter_chip, suggestion, typed_dropdown_field,
};
use anti_webui_md3e::icons::{self, Symbol};
use anti_webui_md3e::typography::TextStyle;
use anti_webui_md3e::{Density, color_scheme, density, set_density};
use std::cell::Cell;

const MONO: &str = "monospace";

thread_local! {
    static HUNDRED: Cell<Option<NodeRef>> = const { Cell::new(None) };
}

/// The input of the dropdown of a hundred items, once the page is built: for `--open`.
pub fn hundred_input() -> Option<NodeRef> {
    HUNDRED.get()
}

pub fn page() -> Div {
    div()
        .flex()
        .flex_col()
        .gap(28.0_f32)
        .child(hundred())
        .child(following())
        .child(unlisted())
        .child(labels())
        .child(drawer_items())
        .child(suggesting())
        .child(dates())
        .child(opening_on_chosen())
        .child(waiting())
}

/// A hundred items with the fiftieth chosen: the menu scrolls, and opens on it. Beside it, a
/// field 400 wide whose menu's items are as wide (392) and keep a long label on one line, where
/// they would be 280 and wrap it, and a plain dropdown whose menu goes 160 high and scrolls.
fn hundred() -> Div {
    let chosen = signal(50u32);
    let wide = signal(1u32);
    let plain = signal("Option 1".to_string());
    let input = node_ref();
    HUNDRED.set(Some(input));
    section("Menus that scroll, and as wide as their field").child(
        row()
            .items_start()
            .child(typed_dropdown_field(
                chosen,
                || (1..=100).map(|i| (i, format!("Item {i}"))).collect(),
                |v| format!("Item {v}"),
                TextFieldStyle::new()
                    .label("One of a hundred")
                    .input_ref(input),
                false,
            ))
            .child(
                typed_dropdown_field(
                    wide,
                    || {
                        vec![
                            (0, "Short".to_string()),
                            (
                                1,
                                "An option whose label is longer than a 280 px row".to_string(),
                            ),
                            (2, "Another".to_string()),
                        ]
                    },
                    |v| v.to_string(),
                    TextFieldStyle::new().label("As wide as its field"),
                    false,
                )
                .w(400.0_f32),
            )
            .child(dropdown_field(
                plain,
                (1..=12).map(|i| format!("Option {i}")).collect(),
                TextFieldStyle::new()
                    .label("At most 160 high")
                    .menu_max_height(160.0),
                false,
            )),
    )
}

const KINDS: [&str; 3] = ["Fruit", "Vegetables", "Grains"];

/// A dropdown whose options are those of the kind chosen beside it. What it holds stays when the
/// kind changes, and is then not among the options.
fn following() -> Div {
    let kind = signal(0usize);
    let food = signal("pear");
    let options = move || {
        let names: &[(&'static str, &str)] = match kind.get() {
            0 => &[("apple", "Apple"), ("pear", "Pear"), ("plum", "Plum")],
            1 => &[("leek", "Leek"), ("kale", "Kale")],
            _ => &[
                ("oats", "Oats"),
                ("rye", "Rye"),
                ("rice", "Rice"),
                ("millet", "Millet"),
            ],
        };
        names.iter().map(|(v, l)| (*v, l.to_string())).collect()
    };
    section("Options that follow another control").child(
        row()
            .items_start()
            .child(connected_button_group(
                KINDS,
                ButtonStyle::tonal().size(ButtonSize::ExtraSmall),
                move |i| kind.get() == i,
                move |i| kind.set(i),
            ))
            .child(typed_dropdown_field(
                food,
                options,
                |v| format!("{v}, not of this kind"),
                TextFieldStyle::new().label("Food"),
                false,
            )),
    )
}

/// A value that no option equals: the field says what the fallback says, and nothing is marked.
fn unlisted() -> Div {
    let rate = signal(59.94f64);
    section("A value no option has").child(row().items_start().child(typed_dropdown_field(
        rate,
        || {
            [50.0, 60.0, 75.0, 120.0]
                .into_iter()
                .map(|hz: f64| (hz, format!("{hz} Hz")))
                .collect()
        },
        |_| "(custom)".to_string(),
        TextFieldStyle::new().label("Refresh rate"),
        true,
    )))
}

/// Builds what `f` builds in the compact sizes, whatever the window's are. A menu reads the
/// density when it opens, so `compact` does not reach the menu of a dropdown it builds.
fn compact<T>(f: impl FnOnce() -> T) -> T {
    let before = density();
    set_density(Density::Compact);
    let built = f();
    set_density(before);
    built
}

/// What a row or a column is.
fn caption(line: &'static str) -> Text {
    TextStyle::LABEL_MEDIUM
        .apply(text(line))
        .dyn_style(|s| s.text_color(color_scheme().on_surface_variant))
}

/// Single choices and values in a family of their own, beside the same in Roboto Flex. "flat" and
/// "auto" have as many letters: in monospace they take the same room, in Roboto Flex they don't.
fn labels() -> Div {
    let line = |family: Option<&'static str>| {
        let chosen = signal(2usize);
        let mut group = ButtonStyle::tonal().size(ButtonSize::ExtraSmall);
        let mut chip = ChipStyle::new();
        if let Some(family) = family {
            group = group.font_family(family);
            chip = chip.font_family(family);
        }
        row()
            .child(caption(family.unwrap_or("Roboto Flex")).w(96.0_f32))
            .child(compact(|| {
                connected_button_group(
                    ["flat", "auto", "adaptive"],
                    group,
                    move |i| chosen.get() == i,
                    move |i| chosen.set(i),
                )
            }))
            .child(
                row()
                    .gap(8.0_f32)
                    .child(styled_filter_chip("flat", signal(false), chip.clone()))
                    .child(styled_filter_chip("auto", signal(false), chip.clone()))
                    .child(styled_filter_chip("adaptive", signal(true), chip)),
            )
    };
    let modes = || {
        vec![
            "2560x1600@120.002".to_string(),
            "1920x1200@60.000".to_string(),
            "1280x800@60.000".to_string(),
        ]
    };
    let field = |family: Option<&'static str>| {
        let mut style = TextFieldStyle::new().label("Mode");
        if let Some(family) = family {
            style = style.font_family(family);
        }
        dropdown_field(signal(modes()[0].clone()), modes(), style, true)
    };
    section("Labels in another family")
        .child(line(None))
        .child(line(Some(MONO)))
        .child(
            row()
                .child(caption("dropdown").w(96.0_f32))
                .child(field(None))
                .child(field(Some(MONO))),
        )
}

const PAGES: [(&Symbol, &str); 6] = [
    (icons::KEYBOARD, "Input"),
    (icons::MOUSE, "Cursor"),
    (icons::DESKTOP_WINDOWS, "Displays"),
    (icons::DASHBOARD, "Layout"),
    (icons::WALLPAPER, "Wallpaper"),
    (icons::APPS, "Default apps"),
];

/// A column of drawer items, `first` of them selected to start with.
fn drawer(title: &'static str, with_icons: bool, first: usize) -> Div {
    let chosen = signal(first);
    div()
        .flex()
        .flex_col()
        .w(184.0_f32)
        .gap(2.0_f32)
        .child(caption(title).pl(12.0_f32).pb(6.0_f32))
        .children(
            PAGES
                .into_iter()
                .enumerate()
                .map(|(i, (symbol, label))| {
                    let style = if with_icons {
                        DrawerItemStyle::new().icon(symbol)
                    } else {
                        DrawerItemStyle::new()
                    };
                    styled_drawer_item(label, move || chosen.get() == i, style)
                        .on_click(move |_| chosen.set(i))
                })
                .collect::<Vec<_>>(),
        )
}

/// Fruit with how often each was used.
const FRUIT: [(&str, u32); 8] = [
    ("Apple", 41),
    ("Apricot", 3),
    ("Banana", 17),
    ("Blackberry", 2),
    ("Cherry", 9),
    ("Grape", 12),
    ("Lemon", 5),
    ("Lime", 1),
];

/// Accounts with their kinds: two are called Rent.
const ACCOUNTS: [(&str, &str); 7] = [
    ("Current account", "asset"),
    ("Savings", "asset"),
    ("Credit card", "liability"),
    ("Rent", "expense"),
    ("Rent", "income"),
    ("Groceries", "expense"),
    ("Salary", "income"),
];

/// The accounts that what is typed is in the name or the kind of: those named so, then those
/// whose names start so, then those with it in their names, then those of a kind with it, each
/// in their order. Nothing typed is all of them.
fn ranked(typed: &str, chosen: Option<usize>) -> Vec<Suggestion<usize>> {
    let typed = typed.trim().to_lowercase();
    let rank = |name: &str, kind: &str| {
        let name = name.to_lowercase();
        if typed.is_empty() || name == typed {
            Some(0)
        } else if name.starts_with(&typed) {
            Some(1)
        } else if name.contains(&typed) {
            Some(2)
        } else {
            kind.contains(&typed).then_some(3)
        }
    };
    let mut found: Vec<(u8, usize)> = ACCOUNTS
        .iter()
        .enumerate()
        .filter_map(|(i, (name, kind))| rank(name, kind).map(|r| (r, i)))
        .collect();
    found.sort();
    found
        .into_iter()
        .map(|(_, i)| {
            let (name, kind) = ACCOUNTS[i];
            suggestion(i, name)
                .trailing(kind)
                .selected(chosen == Some(i))
        })
        .collect()
}

/// Two autocomplete fields. The fruit are suggested once something is typed, with how often each
/// was used in monospace, and Enter takes one only once the arrows have reached it. The accounts,
/// compact and in a list 7 rows high, are there with the focus, ranked as `ranked` has them, with
/// their kinds in monospace, and Enter takes the first unless the arrows went elsewhere: "rent"
/// and Enter is Rent, not Current account.
fn suggesting() -> Div {
    let fruit = signal(String::new());
    let account = signal(String::new());
    let chosen = signal(None::<usize>);
    let fruit_field = autocomplete_field(
        fruit,
        move || {
            let typed = fruit.get().trim().to_lowercase();
            if typed.is_empty() {
                return Vec::new();
            }
            FRUIT
                .iter()
                .filter(|(name, _)| name.to_lowercase().contains(&typed))
                .map(|&(name, used)| suggestion(name, name).trailing(format!("×{used}")))
                .collect()
        },
        AutocompleteStyle::new()
            .field(
                TextFieldStyle::new()
                    .label("Fruit")
                    .placeholder("Type a fruit"),
            )
            .max_height(176.0)
            .trailing_font_family(MONO),
    );
    let account_field = compact(|| {
        autocomplete_field(
            account,
            move || ranked(&account.get(), chosen.get()),
            AutocompleteStyle::new()
                .field(TextFieldStyle::new().label("Account"))
                .trailing_font_family(MONO)
                .enter_takes(EnterTakes::First)
                .open_on_focus()
                .max_rows(7)
                .on_take(move |i| chosen.set(Some(*i))),
        )
    });
    section("Fields that suggest").child(
        row()
            .items_start()
            .child(caption("standard").w(96.0_f32))
            .child(fruit_field)
            .child(caption("compact").w(64.0_f32))
            .child(account_field),
    )
}

/// Two date fields that take d/M/yyyy and yyyy-mm-dd: one that writes d/M/yyyy, in monospace,
/// with weeks from Monday, and a compact one that writes ISO, whose calendar is compact too.
fn dates() -> Div {
    let day = signal(String::new());
    let iso = signal(String::new());
    let field = |label: &'static str| TextFieldStyle::new().label(label).font_family(MONO);
    section("Date fields").child(
        row()
            .items_start()
            .child(caption("standard").w(96.0_f32))
            .child(date_field(
                day,
                DateFieldStyle::new()
                    .field(field("Date"))
                    .format(DateFormat::DayMonthYear)
                    .calendar(DatePickerStyle::new().first_weekday(1)),
            ))
            .child(caption("compact").w(64.0_f32))
            .child(compact(|| {
                date_field(iso, DateFieldStyle::new().field(field("ISO date")))
            })),
    )
}

/// A compact account field that holds Groceries, emptied when it gets the focus, as a field to
/// search in: its list opens on Groceries, so that Tab then Enter keeps it, Down and Up go on from
/// it, and what is typed searches as above. Left, it says the account chosen again.
fn opening_on_chosen() -> Div {
    let account = signal("Groceries".to_string());
    let chosen = signal(Some(5usize));
    let name = move || {
        chosen
            .get()
            .map_or(String::new(), |i| ACCOUNTS[i].0.to_string())
    };
    let field = TextFieldStyle::new()
        .label("Account")
        .on_focus_change(move |on| account.set(if on { String::new() } else { untrack(name) }));
    let account_field = compact(|| {
        autocomplete_field(
            account,
            move || ranked(&account.get(), chosen.get()),
            AutocompleteStyle::new()
                .field(field)
                .trailing_font_family(MONO)
                .enter_takes(EnterTakes::First)
                .open_on_focus()
                .open_on_selected()
                .max_rows(7)
                .on_take(move |i| chosen.set(Some(*i))),
        )
    });
    section("A list that opens on what is chosen").child(
        row()
            .items_start()
            .child(caption("compact").w(96.0_f32))
            .child(account_field),
    )
}

/// What is wrong with an amount whose commas do not separate thousands.
fn commas(text: &str) -> Option<String> {
    let whole = text.split('.').next().unwrap_or_default();
    whole
        .split(',')
        .skip(1)
        .any(|group| group.len() != 3)
        .then(|| "A comma only separates thousands".to_string())
}

/// Two amount fields that refuse a comma that does not separate thousands: one that says so only
/// once the amount is entered, with Enter or by leaving the field, so that "1," on the way to
/// "1,234.50" is no error, and one that says so at once.
fn waiting() -> Div {
    let entered = signal(String::new());
    let typed = signal(String::new());
    let amount = |label: &'static str| TextFieldStyle::new().label(label).font_family(MONO);
    section("Complaints that wait for what is typed to be entered").child(
        row()
            .items_start()
            .child(caption("standard").w(96.0_f32))
            .child(outlined_text_field(
                entered,
                amount("Once entered").complaint_once_entered(move || entered.with(|t| commas(t))),
            ))
            .child(outlined_text_field(
                typed,
                amount("At once").complaint(move || typed.with(|t| commas(t))),
            )),
    )
}

/// Compact drawer items, with icons and without, beside standard ones without.
fn drawer_items() -> Div {
    section("Drawer items, compact and without icons").child(
        row()
            .items_start()
            .gap(24.0_f32)
            .child(compact(|| drawer("compact, icons", true, 0)))
            .child(compact(|| drawer("compact, no icons", false, 2)))
            .child(drawer("standard, no icons", false, 2)),
    )
}
