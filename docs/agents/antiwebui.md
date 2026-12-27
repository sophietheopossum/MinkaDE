# AntiWebUI, the toolkit (`AntiWebUI/`)

Notes for work in `AntiWebUI/` and for using it from an app. The submodule is Sophie's fork of
bea4dev's project, so it holds no notes file of its own: they are here. What the apps should look
like is in `docs/agents/ui.md`.

**AntiWebUI is the `AntiWebUI/` submodule** (Sophie's fork; `upstream` is bea4dev) since
18/11/2026. Apps depend on it by path (`../AntiWebUI/src/anti-webui`, `.../anti-webui-md3e`), so
they all build one revision, and a missing or awkward widget is fixed there. MinkaShell, MinkaMon,
MinkaSyu, MinkaShot, MinkaConf, MinkaLedger's new window and `tools/md3e-trial` are on it.

## What the fork has

- **Compact sizes exist:** call `anti_webui_md3e::set_density(Density::Compact)` before the first
  view (28 px buttons and icon buttons, 36 px text fields and drawer items, 32 px menu rows, a
  40x24 switch, thin sliders, a 44 px floating toolbar, a 240 px date picker with 32 px cells,
  28 px checkboxes and radio buttons). An app at Standard density can make one checkbox or radio
  button compact with `CheckboxStyle::compact()` or `RadioStyle::compact()`, as MinkaSyu's lists
  do (the fork, 10/12/2026). Chips (32 px), list rows and the search bar have no compact size yet.
- **A headless picture shows the window at rest** (the fork, 6/12/2026): `headless::render_rgba`,
  `render_settled_rgba` and `render_with_popups_rgba` run frames until nothing moves (10 s at
  most, `SETTLING_AT_MOST`), so an indicator or a popup is drawn where it ends up, not where it
  starts. `render_driven_rgba` is for a chosen moment of an animation, which its `drive` reaches
  (MinkaShot's countdown, MinkaConf's `displays-countdown`). What never stops is drawn at the
  bound, so those pictures differ slightly from run to run.
- **Run the picture tests on software GL** (27/12/2026): `WGPU_BACKEND=gl LIBGL_ALWAYS_SOFTWARE=1`
  with Mesa's EGL. Without `WGPU_BACKEND`, wgpu takes the real GPU. They pass side by side; a
  picture that differs from run to run is a fault to look for, not a reason for
  `--test-threads=1`.
- **A window with no window is driven through `headless`**, in tests and in `--shot` pictures:
  `first_layout`, `first_frame`, `point_at`, `pointer_button`, `click`, `turn_wheel`, `press_key`,
  `press_key_with`, `type_text`, `popups_shown` and `show_popup`, with `middle(rect)` for what to
  aim at. Do not write a `WindowEvent` by hand for what one of these does; `show_popup` puts a
  popup where its placement says at any scale, which hand-made answers did not (the fork,
  27/12/2026).
- **An md3e menu can hang from a point** (a context menu): `MenuStyle::at(signal)` with the
  rectangle in window physical pixels, as the ledger's copy menu does (the fork, 6/12/2026).
- **md3e has an autocomplete field and a date field** (the fork, 7/12/2026). `autocomplete_field`
  shows suggestions the caller ranks in a list under the field (`EnterTakes`, `open_on_focus`,
  `open_on_selected`, `max_rows`, `on_take`, `on_close`). `date_field` takes a date typed d/M/yyyy
  or ISO, writes it as its `DateFormat` says, and opens a calendar docked under it
  (`DatePickerStyle::today` and `first_weekday`). A text field can say what is wrong with what is
  typed (`TextFieldStyle::complaint`, or `complaint_once_entered`, which waits for Enter or for the
  field to be left). The ledger's inputs kit is built on them. In a field of one row, an Enter
  held with Ctrl, Alt or the logo key enters nothing and is left to the form around it (the
  ledger's Ctrl+Enter).
- **A popup that grabs nothing can close on a press outside, as a menu does**
  (`Popup::closes_on_press_outside()`, the fork's core, 7/12/2026): the press then does nothing
  else, and the keyboard stays where it was. The autocomplete's list uses it.
- **An md3e button can take the error colours:** `ButtonStyle::error()` (the fork, 8/12/2026)
  puts the scheme's error roles where the button has its primary ones (filled: `error` with
  `on_error`, amber with GROUND in Proustite; tonal: `error_container`; the others: an `error`
  label). It is for an action that cannot be taken back, or the way to one: the ledger's "Empty
  the book" and "empty this book…". A toggle button keeps its own colours.
- **The desktop's file chooser is in the fork** (`anti_webui::shell::file_chooser`, feature
  `shell-file-chooser`, 11/12/2026): `open` and `save` ask xdg-desktop-portal's FileChooser and
  answer a path or `Cancelled`. Its tests run a private dbus-daemon with no service directories.
  A test or a picture must never reach the session's bus, where a portal call opens a chooser on
  her desktop: the ledger attaches the portal only in a real window.
- **An md3e text field can be focused from code:** give it `TextFieldStyle::input_ref(r)` and
  call `r.focus()` (AntiWebUI 2ed16ad, 18/11/2026).
- **The X11 backend no longer comes in uninvited:** in the fork, the workspace's `anti-webui`
  dependency has `default-features = false`, and anti-webui-md3e asks for the defaults only for
  its own examples and tests. Worth offering upstream.
- **Component labels are Roboto Flex** (`typography::FONT_FAMILY`, set on the text node) unless
  the style names another family (the fork, 28/11/2026). `font_family` on `ButtonStyle` and
  `ChipStyle` sets the family of the label, and on `MenuStyle` that of the items. On
  `TextFieldStyle` it sets the family of what is typed or chosen, of the placeholder, prefix and
  suffix, and of a dropdown's menu items; the field's own label and its supporting text stay
  Roboto Flex. Each keeps md3e's size, weight and letter spacing.
