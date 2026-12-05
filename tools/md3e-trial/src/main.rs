//! A window for trying the Material 3 Expressive widgets of AntiWebUI (`anti-webui-md3e`).
//!
//! ```sh
//! cargo run --release                       # or MinkaDE's target/release/md3e-trial
//! cargo run --release -- inputs             # start on a page
//! cargo run --release -- --palette material
//! ```
//!
//! Pages: actions, selection, communication, containment, dragging, navigation, inputs, and this
//! tool's own three: fonts (Noto Sans beside Roboto Flex), fork (what MinkaDE's AntiWebUI fork
//! adds to the widgets) and toolkit (the toolkit's own menu and text fields, which MinkaShell and
//! MinkaSyu draw).
//! Palettes: proustite (the one it starts in), material, red. `--light` starts in the light scheme.
//!
//! In the window, the moon button in the bar switches dark and light, and the three buttons in
//! the strip at the bottom switch the palette.
//!
//! `src/pages/` is the `showcase` example of anti-webui-md3e (bea4dev, MIT OR Apache-2.0), copied
//! unchanged from the AntiWebUI revision named in `Cargo.toml`. Edit the pages to try things.
//! `src/fonts.rs`, `src/fork.rs` and `src/toolkit.rs` are not from there.
//!
//! `--shot <page> <file.png>` writes a page to a file without opening a window, 1300 x 1000
//! logical pixels at scale 1.8 unless `--scale` says otherwise. `--open` takes the fork page with
//! its menu of a hundred items open. The toolkit page is always taken with its menu open.

// The pages are upstream's and stay as they are, untyped float literals included.
#[allow(float_literal_f32_fallback)]
mod pages;

mod fonts;
mod fork;
mod toolkit;

use anti_webui::app::headless;
use anti_webui::prelude::*;
use anti_webui_md3e::components::{
    AppBarKind, AppBarScroll, ButtonSize, ButtonStyle, IconButtonStyle, TopAppBar,
    connected_button_group, icon_button, icon_toggle_button, nav_item, top_app_bar_over,
    wide_navigation_rail,
};
use anti_webui_md3e::typography::TextStyle;
use anti_webui_md3e::{
    ColorScheme, color_scheme, icons, motion, set_color_scheme, set_color_scheme_animated,
};
use std::cell::Cell;
use std::rc::Rc;

/// The size of a shot, in logical pixels, and the scale it is taken at unless `--scale` says.
const SHOT: (f64, f64, f64) = (1300.0, 1000.0, 1.8);

const PAGES: [(&str, &str); 10] = [
    ("actions", "Actions"),
    ("selection", "Selection"),
    ("communication", "Feedback"),
    ("containment", "Containers"),
    ("dragging", "Dragging"),
    ("navigation", "Navigation"),
    ("inputs", "Inputs"),
    ("fonts", "Fonts"),
    ("fork", "Fork"),
    ("toolkit", "Toolkit"),
];

/// The palettes: what `--palette` calls them, and what their buttons say.
const PALETTES: [(&str, &str); 3] = [
    ("material", "Material"),
    ("proustite", "Proustite"),
    ("red", "Red seed"),
];

/// The scheme of a palette: Proustite's is the `proustite` crate's, which every MinkaDE app draws
/// with. Proustite has no light scheme, so in light it is the one Material grows from its red, as
/// "Red seed" is in both.
fn scheme(palette: usize, dark: bool) -> ColorScheme {
    match (PALETTES[palette].0, dark) {
        ("proustite", true) => proustite::scheme(),
        ("proustite" | "red", _) => ColorScheme::from_seed(rgb(proustite::RED), dark),
        (_, true) => ColorScheme::dark(),
        (_, false) => ColorScheme::light(),
    }
}

/// The theme of the toolkit's own widgets: Proustite's is the `proustite` crate's, as every MinkaDE
/// app installs it with the scheme; the others are the toolkit's own.
fn widgets(palette: usize, dark: bool) -> Theme {
    match (PALETTES[palette].0, dark) {
        ("proustite", true) => proustite::widget_theme(),
        (_, true) => Theme::dark(),
        (_, false) => Theme::light(),
    }
}

fn page(name: &str) -> Div {
    match name {
        "actions" => pages::actions::page(),
        "selection" => pages::selection::page(),
        "communication" => pages::communication::page(),
        "containment" => pages::containment::page(),
        "dragging" => pages::dragging::page(),
        "navigation" => pages::navigation::page(),
        "inputs" => pages::inputs::page(),
        "fonts" => fonts::page(),
        "fork" => fork::page(),
        "toolkit" => toolkit::page(),
        _ => div(),
    }
}

/// The whole window: a rail that opens, a bar with the title and the dark switch, the page, and
/// a strip with the palette buttons below it.
fn app(first: usize, palette_at_start: usize, dark_at_start: bool) -> Div {
    let current = signal(first);
    let dark = signal(dark_at_start);
    let palette = signal(palette_at_start);
    let rail_open = signal(false);
    // The first scheme is there at once; the ones after it come in over a few frames.
    let shown = Rc::new(Cell::new(false));
    effect(move || {
        let colors = scheme(palette.get(), dark.get());
        set_theme(widgets(palette.get(), dark.get()));
        if shown.replace(true) {
            set_color_scheme_animated(colors, motion::default_effects());
        } else {
            set_color_scheme(colors);
        }
    });
    let destinations = vec![
        nav_item(icons::TOUCH_APP, PAGES[0].1),
        nav_item(icons::TOGGLE_ON, PAGES[1].1),
        nav_item(icons::NOTIFICATIONS, PAGES[2].1),
        nav_item(icons::DASHBOARD, PAGES[3].1),
        nav_item(icons::PAN_TOOL, PAGES[4].1),
        nav_item(icons::EXPLORE, PAGES[5].1),
        nav_item(icons::KEYBOARD, PAGES[6].1),
        nav_item(icons::TEXT_FIELDS, PAGES[7].1),
        nav_item(icons::ARROW_DROP_DOWN, PAGES[8].1),
        nav_item(icons::WIDGETS, PAGES[9].1),
    ];
    let content = for_each(
        move || vec![current.get()],
        |i| *i,
        move |i| {
            let bar = TopAppBar::new(AppBarKind::LargeFlexible, PAGES[i].1)
                .subtitle("Material 3 Expressive on AntiWebUI")
                .action(icon_toggle_button(
                    icons::DARK_MODE,
                    dark,
                    IconButtonStyle::standard(),
                ))
                .action(icon_button(icons::MORE_VERT));
            top_app_bar_over(
                bar,
                AppBarScroll::ExitUntilCollapsed,
                div()
                    .flex()
                    .flex_col()
                    .child(page(PAGES[i].0).p(24.0_f32).pb(120.0_f32)),
            )
            .absolute()
            .left(0.0)
            .top(0.0)
            .right(0.0)
            .bottom(0.0)
            .dyn_style(|s| s.bg(color_scheme().surface))
        },
    )
    .enter(|s| s.opacity(0.0_f32).translate_y(24.0_f32))
    .exit(|s| s.opacity(0.0_f32))
    .transition(Transition::ms(220).cubic_bezier(0.05, 0.7, 0.1, 1.0));
    let palettes = connected_button_group(
        PALETTES.map(|p| p.1),
        ButtonStyle::tonal().size(ButtonSize::ExtraSmall),
        move |i| palette.get() == i,
        move |i| palette.set(i),
    );
    div()
        .size_full()
        .flex()
        .flex_row()
        .dyn_style(|s| {
            let c = color_scheme();
            s.bg(c.surface).text_color(c.on_surface)
        })
        .child(wide_navigation_rail(
            destinations,
            move || current.get(),
            move |i| current.set(i),
            move || rail_open.get(),
            Some(
                div().pl(28.0_f32).child(
                    icon_button(icons::MENU).on_click(move |_| rail_open.update(|v| *v = !*v)),
                ),
            ),
        ))
        .child(
            div()
                .flex()
                .flex_col()
                .flex_grow(1.0_f32)
                .flex_basis(0.0)
                .min_w(0.0)
                .child(
                    div()
                        .relative()
                        .flex_grow(1.0_f32)
                        .flex_basis(0.0)
                        .min_h(0.0)
                        .overflow_hidden()
                        .child(content),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .flex_none()
                        .items_center()
                        .gap(16.0_f32)
                        .px(24.0_f32)
                        .py(10.0_f32)
                        .dyn_style(|s| {
                            let c = color_scheme();
                            s.bg(c.surface_container).text_color(c.on_surface_variant)
                        })
                        .child(TextStyle::LABEL_LARGE.apply(text("Palette")))
                        .child(palettes),
                ),
        )
}

fn usage() -> ! {
    eprintln!(
        "usage: md3e-trial [page] [--palette material|proustite|red] [--light]\n       \
         md3e-trial --shot <page> <file.png> [--scale <s>] [--palette ...] [--light]\n       \
         md3e-trial --shot fork <file.png> --open [--scale <s>] [--palette ...] [--light]\n\
         pages: {}",
        PAGES.map(|p| p.0).join(", ")
    );
    std::process::exit(2)
}

/// Opens the fork page's menu of a hundred items as the keys do: the focus on its field, then
/// Down.
fn open_hundred(ui: &mut anti_webui::core::Ui) {
    use anti_webui::core::event::{KeyEvent, WindowEvent};
    let Some(input) = fork::hundred_input() else {
        return;
    };
    input.focus();
    ui.update();
    ui.handle_event(WindowEvent::Key(KeyEvent {
        key: Key::Named(NamedKey::ArrowDown),
        text: None,
        modifiers: Modifiers::default(),
        pressed: true,
        repeat: false,
    }));
    ui.update();
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--help" || a == "-h") {
        usage();
    }
    let page_index = |name: &str| PAGES.iter().position(|p| p.0 == name);
    let dark = !args.iter().any(|a| a == "--light");
    let palette = match args.iter().position(|a| a == "--palette") {
        Some(i) => args
            .get(i + 1)
            .and_then(|name| PALETTES.iter().position(|p| p.0 == name))
            .unwrap_or_else(|| usage()),
        None => PALETTES
            .iter()
            .position(|p| p.0 == "proustite")
            .unwrap_or(0),
    };
    if let Some(i) = args.iter().position(|a| a == "--shot") {
        let (Some(name), Some(file)) = (args.get(i + 1), args.get(i + 2)) else {
            usage()
        };
        let first = page_index(name).unwrap_or_else(|| usage());
        let scale = match args.iter().position(|a| a == "--scale") {
            Some(i) => args
                .get(i + 1)
                .and_then(|s| s.parse::<f64>().ok())
                .filter(|s| (0.5..=4.0).contains(s))
                .unwrap_or_else(|| usage()),
            None => SHOT.2,
        };
        let (w, h) = (
            (SHOT.0 * scale).round() as u32,
            (SHOT.1 * scale).round() as u32,
        );
        let open = args.iter().any(|a| a == "--open");
        if open && name != "fork" {
            usage()
        }
        if open || name == "toolkit" {
            let drive = if open { open_hundred } else { toolkit::open };
            let pixels = headless::render_with_popups_rgba(
                w,
                h,
                scale,
                move || app(first, palette, dark),
                drive,
            )
            .expect("a shot");
            headless::write_png(file, w, h, &pixels).expect("a shot");
            return;
        }
        headless::render_png(file, w, h, scale, move || app(first, palette, dark)).expect("a shot");
        return;
    }
    let first = args.iter().find_map(|a| page_index(a)).unwrap_or(0);
    App::new()
        .title("Material 3 Expressive trial")
        .app_id("md3e-trial")
        .size(1300, 900)
        .run(move || app(first, palette, dark))
        .unwrap();
}
