//! Settings, in one window over the app: the theme and translucency, how new pages look, what
//! opens at launch, updates, and the workspaces connected here. Each one is kept as it changes.

use notra_ui as nu;
use rune::{Color, Cursor, El, Icon, ScrollSpec, TextEdit, Tx, col, el, icon, row, spacer, text};
use serde::{Deserialize, Serialize};

use crate::style::{Font, PageLook};
use crate::view::Look;
use crate::{App, Sync, icons};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Theme {
    #[default]
    System,
    Light,
    Dark,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum IconStyle {
    Outline,
    #[default]
    TwoTone,
    Solid,
}

/// What opens when Produktive starts.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Startup {
    /// The tabs and page left open last time.
    #[default]
    LastPage,
    /// The workspace's first page, in one tab.
    Home,
}

impl App {
    pub fn open_settings(&mut self) {
        self.menu = None;
        self.palette = None;
        self.settings_search = TextEdit::new("");
        self.settings_pane = Pane::All;
        self.settings_open = true;
    }

    pub fn set_theme(&mut self, theme: Theme) {
        self.theme = theme;
        let _ = self.prefs.set("theme", &theme);
    }

    pub fn set_icon_style(&mut self, style: IconStyle) {
        self.icon_style = style;
        crate::ui::use_icon_style(style);
        if let Err(e) = self.prefs.set("icon_style", &style) {
            self.say(
                format!("Couldn’t keep the icon style for next time. {e}"),
                self.now,
            );
        }
    }

    /// Changes how pages without a look of their own appear.
    pub fn set_default_look(&mut self, f: impl FnOnce(&mut PageLook)) {
        f(&mut self.default_look);
        self.default_look.locked = false;
        let _ = self.prefs.set("default_look", &self.default_look);
    }

    pub fn set_startup(&mut self, startup: Startup) {
        self.startup = startup;
        let _ = self.prefs.set("startup", &startup);
    }

    /// Whether the window draws dark: the system's choice unless a theme is picked.
    pub fn is_dark(&self, system: bool) -> bool {
        match self.theme {
            Theme::System => system,
            Theme::Light => false,
            Theme::Dark => true,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Pane {
    All,
    Appearance,
    Pages,
    Startup,
    Updates,
    Workspace,
}

impl Pane {
    const LIST: [Self; 6] = [
        Self::All,
        Self::Appearance,
        Self::Pages,
        Self::Startup,
        Self::Updates,
        Self::Workspace,
    ];

    fn title(self) -> &'static str {
        match self {
            Self::All => "All Settings",
            Self::Appearance => "Appearance",
            Self::Pages => "Pages",
            Self::Startup => "Startup",
            Self::Updates => "Updates",
            Self::Workspace => "Workspace",
        }
    }

    fn tile(self) -> (&'static Icon, &'static str) {
        match self {
            Self::All => (&icons::SETTINGS, "#777E8A"),
            Self::Appearance => (&icons::PALETTE, "#7851CB"),
            Self::Pages => (&icons::FILE_TEXT, "#167AE6"),
            Self::Startup => (&icons::WINDOW, "#E77925"),
            Self::Updates => (&icons::SETTINGS_SYNC, "#2A9B65"),
            Self::Workspace => (&icons::APPS, "#475469"),
        }
    }

    fn key(self) -> String {
        match self {
            Self::All => "all".into(),
            _ => self.title().to_ascii_lowercase(),
        }
    }

    fn hint(self) -> &'static str {
        match self {
            Self::All => "",
            Self::Appearance => {
                "System follows the appearance of your computer. Translucency is available where the desktop supports it."
            }
            Self::Pages => {
                "These defaults apply to pages without their own font, text size or width settings."
            }
            Self::Startup => {
                "Last session restores your open tabs. Home starts with the first page in the workspace."
            }
            Self::Updates => {
                "Automatic updates install in the background. Restart Produktive to use the new version."
            }
            Self::Workspace => {
                "Use the workspace menu in the sidebar to switch between connected workspaces."
            }
        }
    }
}

fn color(value: &str) -> Color {
    rune::color::hex(value).expect("a settings colour")
}

fn clear_search(s: &mut App, tx: &mut Tx) {
    s.settings_search = TextEdit::new("");
    tx.scroll_to_y("settings-scroll", 0.);
}

fn sidebar(s: &App, look: &Look, t: &nu::Theme, width: f32) -> El {
    let filtering = !s.settings_search.text.trim().is_empty();
    let mut field = nu::InputGroup::new(&s.settings_search)
        .leading_icon(&icons::SEARCH)
        .size(nu::InputSize::Sm)
        .placeholder("Search")
        .label("Search settings")
        .on_edit(|s: &mut App| &mut s.settings_search)
        .on_change(|_: &mut App, tx: &mut Tx| tx.scroll_to_y("settings-scroll", 0.));
    if !s.settings_search.text.is_empty() {
        field = field.trailing(
            nu::InputGroup::icon_button(&icons::X, "Clear search")
                .on_press_tx(clear_search)
                .build(t)
                .key("settings-search-clear"),
        );
    }
    let mut nav = col()
        .role("tablist")
        .label("Settings categories")
        .w_full()
        .gap(2.);
    for pane in Pane::LIST {
        let on = !filtering && s.settings_pane == pane;
        let (glyph, tint) = pane.tile();
        let tile = row()
            .size(21., 21.)
            .center()
            .radius(5.)
            .continuous_corners()
            .fill(if on {
                Color::WHITE.alpha(0.23)
            } else {
                color(tint)
            })
            .child(icon(glyph, 16.).color(Color::WHITE).a11y_hidden());
        nav = nav.child(
            row()
                .key(format!("settings-nav-{}", pane.key()))
                .w_full()
                .min_h(34.)
                .px(8.)
                .py(5.)
                .gap(8.)
                .center_y()
                .radius(8.)
                .continuous_corners()
                .fill(if on { t.c.primary } else { Color::TRANSPARENT })
                .hover(if on { t.c.primary } else { look.wash() })
                .role("tab")
                .label(pane.title())
                .focus_selected(on)
                .cursor(Cursor::Pointer)
                .on_press(move |s: &mut App, tx: &mut Tx| {
                    s.settings_pane = pane;
                    clear_search(s, tx);
                })
                .child(tile)
                .child(
                    text(pane.title())
                        .font(look.style(13.5, 19., if on { 540. } else { 420. }))
                        .color(if on { Color::WHITE } else { look.text() })
                        .min_w(0.)
                        .shrink()
                        .wrap(),
                ),
        );
    }
    col()
        .key("settings-sidebar")
        .w(width)
        .shrink_by(0.)
        .h_full()
        .px(10.)
        .fill(if look.dark {
            color("#242427")
        } else {
            color("#ECECF0")
        })
        .border_sides([0., 1., 0., 0.], look.line())
        .child(
            row()
                .w_full()
                .h(62.)
                .px(4.)
                .center_y()
                .child(field.build(t).key("settings-search")),
        )
        .child(
            col()
                .key("settings-nav")
                .w_full()
                .grow(1.)
                .min_h(0.)
                .scroll(ScrollSpec {
                    stick_bottom: false,
                })
                .child(nav),
        )
}

fn setting(name: &str, about: &str, control: El, look: &Look) -> El {
    let details = col()
        .grow(1.)
        .min_w(0.)
        .gap(2.)
        .child(
            text(name.to_owned())
                .key("setting-label")
                .font(look.style(13.5, 19., 430.))
                .color(look.text())
                .wrap(),
        )
        .children((!about.is_empty()).then(|| {
            text(about.to_owned())
                .font(look.style(12., 17., 400.))
                .color(look.muted())
                .wrap()
        }));
    row()
        .w_full()
        .min_h(36.)
        .gap(12.)
        .py(4.)
        .center_y()
        .child(details)
        .child(row().key("setting-control").shrink_by(0.).child(control))
}

/// Keep the same theme choices in the compact overview and the larger Appearance pane.
fn choose_theme(s: &mut App, id: &str) {
    s.set_theme(match id {
        "light" => Theme::Light,
        "dark" => Theme::Dark,
        _ => Theme::System,
    })
}

fn appearance(s: &App, look: &Look, t: &nu::Theme) -> El {
    let choices = [
        ("system", "System", Theme::System),
        ("light", "Light", Theme::Light),
        ("dark", "Dark", Theme::Dark),
    ];
    let mut group = rune_headless::Segmented::new("set-theme")
        .label("Theme")
        .container(row().w_full().py(14.).gap(14.).center_y())
        .on_select(|s: &mut App, _, id| choose_theme(s, id));
    for (index, (id, label, theme)) in choices.into_iter().enumerate() {
        let on = theme == s.theme;
        if on {
            group = group.selected(index);
        }
        let light = theme != Theme::Dark;
        let dark = theme != Theme::Light;
        let paper = if dark { color("#24252C") } else { Color::WHITE };
        let ink = if dark { Color::WHITE } else { Color::BLACK };
        let rail = if light {
            color("#E1E5F4")
        } else {
            color("#37394A")
        };
        let stripe = |width| el().w(width).h(3.).radius(1.5).fill(ink.alpha(0.25));
        let mini = row()
            .size(76., 48.)
            .radius(6.)
            .clip_rounded(6.)
            .box_shadow(nu::shadow(1., 4., 0., Color::BLACK.alpha(0.16)))
            .child(
                col()
                    .w(23.)
                    .h_full()
                    .gap(4.)
                    .padding(4.)
                    .fill(rail)
                    .child(el().w_full().h(5.).radius(2.).fill(t.c.primary))
                    .child(el().w_full().h(3.).radius(1.5).fill(if light {
                        Color::BLACK.alpha(0.17)
                    } else {
                        Color::WHITE.alpha(0.28)
                    })),
            )
            .child(
                col()
                    .grow(1.)
                    .h_full()
                    .padding(7.)
                    .gap(4.)
                    .fill(paper)
                    .child(el().w(24.).h(5.).radius(2.).fill(ink.alpha(0.68)))
                    .child(stripe(38.))
                    .child(stripe(34.))
                    .child(stripe(25.)),
            );
        let sample = row()
            .w_full()
            .h(80.)
            .radius(9.)
            .center()
            .gradient(
                if light {
                    color("#CFE2FF")
                } else {
                    color("#40436C")
                },
                if dark {
                    color("#454C91")
                } else {
                    color("#849FEB")
                },
            )
            .outline(2.5, 2., if on { t.c.primary } else { Color::TRANSPARENT })
            .child(mini)
            .a11y_hidden();
        let tile = col()
            .key(format!("theme-{id}"))
            .min_w(0.)
            .grow(1.)
            .center()
            .gap(9.)
            .cursor(Cursor::Pointer)
            .focus_ring(2., 2., t.c.ring)
            .child(sample)
            .child(
                text(label)
                    .font(look.style(13., 18., if on { 570. } else { 420. }))
                    .color(look.text())
                    .a11y_hidden(),
            );
        group = group.item(rune_headless::SegmentedItem::new(id, label).visual(tile));
    }
    group.build()
}

/// A live sample of the actual page font, size and margins.
fn page_sample(s: &App, look: &Look) -> El {
    let page = look.for_page(s.default_look);
    let sample = col()
        .key("page-sample")
        .w_full()
        .gap(7.)
        .child(
            text("Page preview")
                .font(page.style(20., 26., 600.))
                .color(page.text()),
        )
        .child(
            text("This is how text will look on a new page in your workspace.")
                .key("sample-body")
                .font(page.body())
                .color(page.text())
                .wrap(),
        );
    col()
        .key("settings-page-preview")
        .w_full()
        .py(24.)
        .px(if s.default_look.wide { 16. } else { 58. })
        .fill(look.t.c.background)
        .border(1., look.line())
        .radius(11.)
        .child(sample)
}

/// Samples keep their own style while the rest of the window updates.
fn icon_picker(s: &App, look: &Look, t: &nu::Theme) -> El {
    static OUTLINE: Icon = Icon::svg(
        "lunicons-preview-outline",
        include_str!("../assets/icons/outline/calendar.svg"),
    );
    static TWO_TONE: Icon = Icon::svg(
        "lunicons-preview-two-tone",
        include_str!("../assets/icons/calendar.svg"),
    );
    static SOLID: Icon = Icon::svg(
        "lunicons-preview-solid",
        include_str!("../assets/icons/solid/calendar.svg"),
    );
    let choices = [
        (IconStyle::Outline, "outline", "Outline", &OUTLINE),
        (IconStyle::TwoTone, "two-tone", "Two-tone", &TWO_TONE),
        (IconStyle::Solid, "solid", "Solid", &SOLID),
    ];
    let track = row()
        .padding(4.)
        .gap(2.)
        .radius(18.)
        .center_y()
        .fill(t.c.foreground.alpha(if look.dark { 0.06 } else { 0.05 }));
    let mut group = rune_headless::Segmented::new("set-icon-style")
        .label("Icon style")
        .container(track)
        .on_select(move |s: &mut App, index, _| s.set_icon_style(choices[index].0));
    for (i, (style, id, label, glyph)) in choices.into_iter().enumerate() {
        let on = s.icon_style == style;
        let ink = if on { look.text() } else { look.muted() };
        let mut option = row()
            .key(format!("icon-style-{id}"))
            .h(28.)
            .px(9.)
            .gap(5.)
            .center()
            .radius(14.)
            .focus_ring(2., 1., t.c.ring)
            .cursor(Cursor::Pointer)
            .child(icon(glyph, 16.).color(ink).a11y_hidden())
            .child(text(label).font(t.ty.sm).color(ink).a11y_hidden());
        if on {
            group = group.selected(i);
            option = option
                .fill(if look.dark {
                    Color::WHITE.alpha(0.15)
                } else {
                    Color::WHITE
                })
                .box_shadow(nu::shadow(1., 2., 0., Color::BLACK.alpha(0.12)));
        } else {
            option = option.hover(look.wash());
        }
        group = group.item(rune_headless::SegmentedItem::new(id, label).visual(option));
    }
    group.build()
}

/// Render a single copy of each setting, whether browsing or searching.
fn detail(s: &App, look: &Look, t: &nu::Theme) -> El {
    let theme = nu::SegmentedControl::new("set-theme")
        .size(nu::SegmentedControlSize::Sm)
        .label("Theme")
        .option("system", "System")
        .option("light", "Light")
        .option("dark", "Dark")
        .selected(match s.theme {
            Theme::System => "system",
            Theme::Light => "light",
            Theme::Dark => "dark",
        })
        .on_select(choose_theme)
        .build(t);
    let switch = |key: &'static str, label: &'static str, on: bool, f: fn(&mut App, &mut Tx)| {
        let thumb = el()
            .key("thumb")
            .absolute(if on { 15. } else { 2. }, 2.)
            .size(15., 15.)
            .radius(7.5)
            .fill(Color::WHITE)
            .box_shadow(nu::shadow(1., 2., 0., Color::BLACK.alpha(0.18)))
            .motion(rune::Spring::new(0.16, 0.));
        let track = el()
            .size(32., 19.)
            .radius(9.5)
            .fill(if on { t.c.primary } else { look.fg(0.22) })
            .motion(rune::Spring::new(0.16, 0.))
            .cursor(Cursor::Pointer)
            .child(thumb);
        rune_headless::Switch::new(on, track)
            .label(label)
            .on_toggle_tx(f)
            .build()
            .key(key)
    };
    let translucent = switch(
        "set-translucent",
        "Translucent window",
        s.translucent,
        |s, _| s.toggle_translucent(),
    );
    let font = nu::SegmentedControl::new("set-font")
        .size(nu::SegmentedControlSize::Sm)
        .label("Font")
        .option("default", "Default")
        .option("serif", "Serif")
        .option("mono", "Mono")
        .selected(match s.default_look.font {
            Font::Default => "default",
            Font::Serif => "serif",
            Font::Mono => "mono",
        })
        .on_select(|s: &mut App, id: &str| {
            s.set_default_look(|l| {
                l.font = match id {
                    "serif" => Font::Serif,
                    "mono" => Font::Mono,
                    _ => Font::Default,
                }
            })
        })
        .build(t);
    let small = switch("set-small", "Small text", s.default_look.small, |s, _| {
        s.set_default_look(|l| l.small = !l.small)
    });
    let wide = switch("set-wide", "Full width", s.default_look.wide, |s, _| {
        s.set_default_look(|l| l.wide = !l.wide)
    });
    let startup = nu::SegmentedControl::new("set-startup")
        .size(nu::SegmentedControlSize::Sm)
        .label("Open on launch")
        .option("last", "Last session")
        .option("home", "Home")
        .selected(if s.startup == Startup::Home {
            "home"
        } else {
            "last"
        })
        .on_select(|s: &mut App, id: &str| {
            s.set_startup(if id == "home" {
                Startup::Home
            } else {
                Startup::LastPage
            })
        })
        .build(t);
    let auto = switch(
        "set-auto-update",
        "Install updates automatically",
        s.auto_update,
        |s, _| s.toggle_auto_update(),
    );
    use crate::Update;
    let (label, status) = match &s.update {
        Update::Checking => ("Checking…", "Checking for a newer version".into()),
        Update::Installing(v) => ("Installing…", format!("Installing {v}")),
        Update::Available(r) => ("Install", format!("Version {} is available", r.version)),
        Update::Ready(v) => ("Restart", format!("{v} is ready")),
        Update::Failed(e) => ("Try again", e.clone()),
        Update::UpToDate => ("Check now", "You’re up to date".to_owned()),
        Update::Idle => (
            "Check now",
            format!("Produktive {}", crate::updater::VERSION),
        ),
    };
    let check = nu::Button::new(label)
        .icon(match s.update {
            Update::Available(_) | Update::Installing(_) => &icons::DOWNLOAD,
            _ => &icons::REFRESH,
        })
        .variant(nu::ButtonVariant::Outline)
        .disabled(matches!(s.update, Update::Checking | Update::Installing(_)))
        .on_press_tx(|s: &mut App, tx: &mut Tx| match s.update {
            Update::Available(_) => s.install_update(),
            Update::Ready(_) => s.restart(tx),
            _ => s.check_for_updates(tx.clock()),
        })
        .build(t)
        .key("set-check");
    let workspace = if s.sync == Sync::SignedOut {
        "Not connected".into()
    } else {
        s.workspace_name()
    };
    let connect = nu::Button::new(if s.sync == Sync::SignedOut || s.is_local() {
        "Connect Notion…"
    } else {
        "Connect another…"
    })
    .variant(nu::ButtonVariant::Outline)
    .icon(&icons::BRAND_NOTION)
    .on_press_tx(|s: &mut App, tx: &mut Tx| {
        s.settings_open = false;
        if s.sync == Sync::SignedOut {
            tx.focus("connect-token", false);
        } else {
            s.open_connect(tx);
        }
    })
    .build(t)
    .key("set-connect");
    let mut connections: Vec<(&str, &str, &str, El)> = Vec::new();
    let drive_status;
    if let Some(local) = &s.local {
        let show = nu::Button::new(if cfg!(target_os = "macos") {
            "Show in Finder"
        } else {
            "Show folder"
        })
        .variant(nu::ButtonVariant::Outline)
        .on_press_tx(App::show_database)
        .build(t)
        .key("local-show");
        connections.push((
            "Local workspace",
            "workspace.sqlite3",
            "sqlite data storage folder finder",
            show,
        ));
        let cloud = &local.cloud;
        let label = if cfg!(target_os = "macos") {
            "iCloud sync"
        } else {
            "Sync folder"
        };
        let drive = switch("set-icloud", label, cloud.enabled(), App::toggle_drive);
        let description = if cfg!(target_os = "macos") {
            "Choose a private folder in iCloud Drive. Use the same folder on each Mac to merge your local pages and files."
        } else {
            "Choose the same private synced folder on each computer to merge your local pages and files."
        };
        connections.push((label, description, "icloud drive sync local", drive));
        if cloud.enabled() {
            drive_status = cloud.status();
            let manual = nu::Button::new("Sync now")
                .variant(nu::ButtonVariant::Outline)
                .icon(&icons::REFRESH)
                .disabled(cloud.busy())
                .on_press(|s: &mut App| s.reload())
                .build(t)
                .key("drive-sync-now");
            connections.push((
                &drive_status,
                cloud
                    .error
                    .as_deref()
                    .unwrap_or("Turning off sync keeps both copies."),
                "icloud drive sync",
                manual,
            ));
        } else if let Some(error) = &cloud.error {
            connections.push((
                "Sync unavailable",
                error.as_str(),
                "icloud drive sync",
                el(),
            ));
        }
        connections.push((
            "Notion",
            "Open a separate workspace.",
            "account connect notion",
            connect,
        ));
    } else {
        connections.push((workspace.as_str(), "", "account connect notion", connect));
    }
    if !s.is_local()
        && (s.settings_pane == Pane::Workspace || !s.settings_search.text.trim().is_empty())
    {
        let local = nu::Button::new("Open")
            .variant(nu::ButtonVariant::Outline)
            .icon(&icons::DATABASE)
            .disabled(s.opening_local.is_some())
            .on_press(App::open_local)
            .build(t)
            .key("set-local");
        connections.push((
            "Local workspace",
            "Work without a Notion account.",
            "offline local icloud sync",
            local,
        ));
    }
    let groups = [
        (
            Pane::Appearance,
            vec![
                ("Theme", "", "dark light system colour color", theme),
                (
                    "Icon style",
                    "",
                    "icons lunicons outline solid two-tone two tone",
                    icon_picker(s, look, t),
                ),
                (
                    "Translucent window",
                    "",
                    "transparent blur glass",
                    translucent,
                ),
            ],
        ),
        (
            Pane::Pages,
            vec![
                ("Default font", "", "serif mono typeface", font),
                ("Small text", "", "size", small),
                ("Full width", "", "wide", wide),
            ],
        ),
        (
            Pane::Startup,
            vec![("Open on launch", "", "last session home tabs", startup)],
        ),
        (
            Pane::Updates,
            vec![
                ("Install updates automatically", "", "automatic", auto),
                (
                    "Software update",
                    &status,
                    "version restart check install",
                    check,
                ),
            ],
        ),
        (Pane::Workspace, connections),
    ];
    let search = s.settings_search.text.trim().to_lowercase();
    let searching = !search.is_empty();
    let title = if searching {
        "Search Results"
    } else {
        s.settings_pane.title()
    };
    let done = nu::Button::new("Done")
        .size(nu::ButtonSize::Sm)
        .on_press(|s: &mut App| s.settings_open = false)
        .build(t)
        .key("settings-done");
    let header = row()
        .w_full()
        .h(62.)
        .px(22.)
        .center_y()
        .gap(10.)
        .child(
            text(title)
                .key("settings-title")
                .role("heading")
                .level(2)
                .font(look.style(18., 24., 600.))
                .color(look.text())
                .shrink()
                .truncate(),
        )
        .child(spacer())
        .child(done);
    let mut body = col().w_full().px(22.).pb(22.).gap(13.);
    let mut found = false;
    for (pane, rows) in groups {
        if !searching && s.settings_pane != Pane::All && s.settings_pane != pane {
            continue;
        }
        let mut group = col()
            .key(format!("settings-group-{}", pane.key()))
            .w_full()
            .px(13.)
            .py(2.)
            .radius(11.)
            .continuous_corners()
            .fill(if look.dark {
                color("#303033")
            } else {
                Color::WHITE
            })
            .border(1., look.line());
        let mut count = 0;
        for (name, status, tags, control) in rows {
            if searching {
                let terms = format!("{} {name} {tags}", pane.title()).to_lowercase();
                if !search.split_whitespace().all(|word| terms.contains(word)) {
                    continue;
                }
            }
            if count > 0 {
                group = group.child(el().w_full().h(1.).fill(look.line()));
            }
            let item = if !searching && s.settings_pane == Pane::Appearance && count == 0 {
                appearance(s, look, t)
            } else {
                setting(name, status, control, look)
            };
            group = group.child(item.key(format!("setting-{}-{count}", pane.key())));
            count += 1;
        }
        if count == 0 {
            continue;
        }
        found = true;
        let mut section = col()
            .key(format!("section-{}", pane.key()))
            .w_full()
            .gap(5.);
        if s.settings_pane == Pane::All || searching {
            section = section.child(
                text(pane.title())
                    .font(look.style(13., 18., 580.))
                    .color(look.text()),
            );
        }
        section = section.child(group);
        if s.settings_pane == pane && !searching {
            section = section.child(
                text(pane.hint())
                    .font(look.style(12., 17., 400.))
                    .color(look.muted())
                    .wrap(),
            );
        }
        body = body.child(section);
        if !searching && s.settings_pane == Pane::Pages {
            body = body.child(page_sample(s, look));
        }
    }
    if !found {
        body = body.child(
            text("No matching settings")
                .key("settings-no-results")
                .font(look.style(14., 20., 400.))
                .color(look.muted())
                .wrap(),
        );
    }
    col()
        .key("settings-detail")
        .grow(1.)
        .min_w(0.)
        .h_full()
        .fill(if look.dark {
            color("#1E1E21")
        } else {
            color("#F7F7F9")
        })
        .child(header)
        .child(
            col()
                .key("settings-scroll")
                .w_full()
                .min_h(0.)
                .grow(1.)
                .scroll(ScrollSpec {
                    stick_bottom: false,
                })
                .child(body),
        )
}

pub fn settings_dialog(s: &App, look: &Look, layer: &mut Vec<El>) {
    if !s.settings_open {
        return;
    }
    let mut t = look.t;
    t.c.primary = color(if look.dark { "#0A73DF" } else { "#096CD8" });
    t.c.primary_foreground = Color::WHITE;
    t.c.ring = t.c.primary;
    let width = (look.window_width - 40.).min(804.);
    let height = (look.window_height - 40.).min(686.);
    let sidebar_w = (width * 0.255 + (look.scale - 1.) * 44.).clamp(174., 228.);
    let content = row()
        .key("settings")
        .size(width, height)
        .clip_rounded(16.)
        .child(sidebar(s, look, &t, sidebar_w))
        .child(detail(s, look, &t));
    crate::ui::panel(
        "settings",
        "Settings",
        content,
        look,
        |s| s.settings_open = false,
        layer,
    );
}
