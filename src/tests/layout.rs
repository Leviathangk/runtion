use super::*;

#[test]
fn new_and_sort_fit_in_minimum_window() {
    let mut rt = app(AppSpec {
        init: App::demo,
        setup: None,
        ..spec()
    })
    .headless_runtime((720., 480.), Env::new(true, 1.));
    rt.frame(0.);
    settle(&mut rt);
    tap(&mut rt, "nav-roadmap");
    for key in ["db-new", "sort-button"] {
        let e = rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some(key))
            .expect("toolbar action");
        assert!(
            e.rect[0] >= 0. && e.rect[0] + e.rect[2] <= 720.,
            "{key} outside the window at {:?}",
            e.rect
        );
    }
}

#[test]
fn property_list_scrolls_to_phone() {
    let mut rt = runtime();
    tap(&mut rt, "nav-roadmap");
    tap(&mut rt, "db-col-2");
    tap(&mut rt, "col-type");
    let (x, y) = rt.find("col-type").unwrap();
    for _ in 0..5 {
        rt.wheel(x, y, -150.0);
        rt.frame(1. / 60.);
    }
    settle(&mut rt);
    let y = rt.find("type-phone_number").unwrap().1;
    assert!(y > 0. && y < SIZE.1, "Phone stays offscreen at {y}");
}

#[test]
fn comment_and_sidebar_leave_a_readable_page() {
    let mut rt = app(AppSpec {
        init: App::demo,
        setup: None,
        ..spec()
    })
    .headless_runtime((720., 480.), Env::new(true, 1.));
    rt.frame(0.);
    settle(&mut rt);
    tap(&mut rt, "comments-toggle");
    let e = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("doc-title"))
        .unwrap();
    assert!(
        e.rect[2] > 100.0,
        "Page title has only {} points of width",
        e.rect[2]
    );
}

#[test]
fn settings_switches_have_accessible_names() {
    let mut rt = tall();
    rt.update(|s, _| s.open_settings());
    settle(&mut rt);
    fn switches(tree: &serde_json::Value, found: &mut Vec<(String, bool)>) {
        if tree["role"] == "switch" {
            found.push((
                tree["key"].as_str().unwrap_or("").into(),
                tree["name"].as_str().is_some_and(|n| !n.is_empty()),
            ));
        }
        for child in tree["children"].as_array().into_iter().flatten() {
            switches(child, found)
        }
    }
    let mut found = vec![];
    switches(&rt.accessibility_json(), &mut found);
    assert!(
        found.len() >= 4,
        "Test expected four switches, got {found:?}"
    );
    assert!(
        found.iter().all(|(_, named)| *named),
        "Unnamed switches {found:?}"
    );
}

fn small_screen() -> Runtime<App> {
    let mut rt = app(AppSpec {
        init: App::demo,
        setup: None,
        ..spec()
    })
    .headless_runtime((720., 480.), Env::new(true, 1.));
    rt.frame(0.);
    settle(&mut rt);
    rt
}

fn rect(rt: &Runtime<App>, key: &str) -> [f32; 4] {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("Missing {key}"))
        .rect
}

#[test]
fn narrow_toolbar_keeps_navigation_and_actions_separate() {
    let mut rt = small_screen();
    tap(&mut rt, "comments-toggle");
    for scale in [1.0, 1.5] {
        rt.set_system_text_scale(scale);
        settle(&mut rt);
        let plus = rect(&rt, "new-tab");
        let comments = rect(&rt, "comments-toggle");
        assert!(
            plus[0] + plus[2] <= comments[0],
            "{scale}: {plus:?} overlaps {comments:?}"
        );
    }
    tap(&mut rt, "comments-toggle");
    assert!(rt.find("nav-roadmap").is_some());
}

#[test]
fn text_scale_changes_heading_metrics_and_small_text_is_relative() {
    let mut rt = runtime();
    let before = rect(&rt, "doc-title")[3];
    rt.set_system_text_scale(1.5);
    settle(&mut rt);
    let larger = rect(&rt, "doc-title")[3];
    assert!(larger > before, "system text scale had no effect");
    rt.update(|s, _| s.restyle(|l| l.small = true));
    settle(&mut rt);
    let small = rect(&rt, "doc-title")[3];
    assert!(small < larger && small > before);
}

#[test]
fn emoji_picker_fits_short_windows() {
    let mut rt = small_screen();
    tap(&mut rt, "doc-icon");
    let [x, y, w, h] = rect(&rt, "icon-picker");
    assert!(y >= 0.0 && y + h <= 480. && x >= 0. && x + w <= 720.);
    press(&mut rt, Key::Escape, false);
    assert!(rt.state.menu.is_none());
}

#[test]
fn narrow_toolbar_reserves_space_for_a_busy_indicator() {
    let mut rt = small_screen();
    tap(&mut rt, "comments-toggle");
    for busy in [false, true] {
        rt.update(move |s, _| s.load = if busy { Load::Loading } else { Load::Idle });
        settle(&mut rt);
        let tab = rect(&rt, "tab-t0");
        let plus = rect(&rt, "new-tab");
        let actions = rect(&rt, "toolbar-actions");
        assert!(
            tab[0] + tab[2] <= plus[0],
            "Tab is clipped by the add button: {tab:?}, {plus:?}"
        );
        assert!(
            plus[0] + plus[2] <= actions[0],
            "Add button covers an action: {plus:?}, {actions:?}"
        );
    }
}

#[test]
fn the_save_prompt_guards_restart_from_settings() {
    let mut rt = small_screen();
    rt.update(|s, tx| {
        s.open_settings();
        s.save_failed("Permission denied".into());
        s.restart(tx);
    });
    settle(&mut rt);
    assert!(matches!(
        rt.state.confirm_exit,
        Some(crate::saves::Exit::Restart)
    ));
    tap(&mut rt, "save-stay");
    assert!(rt.state.confirm_exit.is_none());
    assert!(rt.state.unsaved());
}

#[test]
fn a_settings_switch_announces_its_state_and_changes_from_the_keyboard() {
    let mut rt = tall();
    rt.update(|s, tx| {
        s.open_settings();
        tx.focus("set-small", true);
    });
    settle(&mut rt);
    let before = rt.state.default_look.small;
    press(&mut rt, Key::Text(" ".into()), false);
    assert_ne!(rt.state.default_look.small, before);
    fn states(tree: &serde_json::Value) -> Option<&serde_json::Value> {
        if tree["key"] == "set-small" {
            return Some(&tree["states"]);
        }
        tree["children"].as_array()?.iter().find_map(states)
    }
    let tree = rt.accessibility_json();
    let value = if !before { "checked" } else { "unchecked" };
    assert!(
        states(&tree)
            .unwrap()
            .as_array()
            .unwrap()
            .iter()
            .any(|s| s == value)
    );
}

#[test]
fn the_icon_catalog_uses_the_cli_grid_and_preserves_layer_opacity() {
    let mut names = std::collections::HashSet::new();
    for glyph in icons::ALL {
        assert!(names.insert(glyph.name));
        assert_eq!(glyph.view_box(), Some([0., 0., 24., 24.]), "{}", glyph.name);
        assert!(
            glyph.body.contains("fill=\"currentColor\""),
            "{}",
            glyph.name
        );
        assert!(!glyph.body.contains("stroke-width="), "{}", glyph.name);
        assert!(glyph.body.contains("<path "), "{}", glyph.name);
    }
    for glyph in [
        &icons::APPS,
        &icons::SEARCH,
        &icons::TABLE,
        &icons::FONT,
        &icons::LOCK,
        &icons::IMAGE,
    ] {
        assert!(glyph.body.contains("opacity=\"0.4\""), "{}", glyph.name);
    }
}

#[test]
fn menus_share_one_icon_column_and_keep_the_same_label_inset() {
    let mut rt = tall();
    for (trigger, menu) in [("more", "page-menu"), ("user", "user-menu")] {
        tap(&mut rt, trigger);
        let elements = rt.elements();
        let mut count = 0;
        for item in &elements {
            if item
                .key
                .as_deref()
                .is_none_or(|key| !key.starts_with(&format!("{menu}-item-")))
            {
                continue;
            }
            let icon = elements
                .iter()
                .find(|e| e.path == format!("{}/icon", item.path))
                .unwrap_or_else(|| panic!("Missing a leading icon on {}", item.path));
            assert!((icon.rect[0] - item.rect[0] - 10.).abs() < 0.1);
            assert!(
                (icon.rect[1] + icon.rect[3] / 2. - item.rect[1] - item.rect[3] / 2.).abs() < 0.1
            );
            count += 1;
        }
        assert!(count >= 6, "{menu} did not open");
        press(&mut rt, Key::Escape, false);
    }
}

#[test]
fn choosing_an_emoji_updates_the_document_and_its_navigation_entry() {
    let mut s = App::demo();
    s.set_icon(Some("🌱"));
    assert_eq!(s.docs["home"].icon, notion::Icon::Emoji("🌱".into()));
    assert_eq!(s.item("home").unwrap().icon, s.docs["home"].icon);
}

#[test]
fn short_page_menu_can_scroll_to_its_last_action() {
    let mut rt = small_screen();
    tap(&mut rt, "more");
    let (x, y) = rt.find("page-menu-item-page-lock").unwrap();
    for _ in 0..6 {
        rt.wheel(x, y, -150.0);
        rt.frame(1. / 60.);
    }
    settle(&mut rt);
    let [_, top, _, h] = rect(&rt, "page-menu-item-page-trash");
    assert!(
        top > 0.0 && top + h <= 480.0,
        "Trash outside viewport at {top} + {h}"
    );
    tap(&mut rt, "page-menu-item-page-trash");
    assert!(rt.state.confirm_trash.is_some());
}

#[test]
fn table_and_board_edges_line_up_with_their_toolbar_at_desktop_width() {
    let mut rt = runtime();
    tap(&mut rt, "nav-roadmap");
    let [x, _, w, _] = rect(&rt, "db-bar");
    let [head_x, _, head_w, _] = rect(&rt, "db-head");
    assert!(
        (x - head_x).abs() < 1.0 && (w - head_w).abs() < 1.0,
        "table {head_w} for {w} points"
    );
    let add = rect(&rt, "db-col-add");
    assert!(add[0] + add[2] <= x + w + 1.);
    tap(&mut rt, "view-v-board");
    let lane = rect(&rt, "lane-Done");
    assert!(
        (lane[0] + lane[2] - x - w).abs() < 1.5,
        "last lane clipped or undersized at {lane:?}"
    );
}

#[test]
fn gallery_reflows_in_a_narrow_pane_and_keeps_equal_columns() {
    let mut rt = small_screen();
    rt.update(|s, _| {
        s.navigate("roadmap", true);
        s.select_view("v-gallery");
    });
    settle(&mut rt);
    let a = rect(&rt, "tile-r1");
    let b = rect(&rt, "tile-r2");
    let c = rect(&rt, "tile-r3");
    assert!(a[2] >= 180.0 && (a[2] - b[2]).abs() < 1.0, "{a:?}, {b:?}");
    assert!(c[1] > a[1] && (a[0] - c[0]).abs() < 0.1);
}

#[test]
fn calendar_headers_line_up_with_their_day_columns() {
    let mut rt = runtime();
    tap(&mut rt, "nav-roadmap");
    tap(&mut rt, "view-v-calendar");
    for scale in [1.0, 1.5] {
        rt.set_system_text_scale(scale);
        settle(&mut rt);
        for col in 0..7 {
            let header = rect(&rt, &format!("weekday-{col}"));
            let cell = rect(&rt, &format!("day-{}", col + 7));
            assert!(
                (header[0] - cell[0]).abs() < 1.0 && (header[2] - cell[2]).abs() < 1.0,
                "{col} at {scale} has {header:?} vs {cell:?}"
            );
        }
    }
}

#[test]
fn the_sidebar_controls_and_the_reading_column_each_share_their_edges() {
    for rt in [small_screen(), runtime()] {
        let home = rect(&rt, "nav-home");
        for key in ["nav-search", "workspace", "user"] {
            let item = rect(&rt, key);
            assert!(
                (item[0] - home[0]).abs() < 0.5 && (item[2] - home[2]).abs() < 0.5,
                "{key} {item:?} vs {home:?}"
            );
        }
        let title = rect(&rt, "doc-title");
        let text = rect(&rt, "b-h-p1");
        assert!(
            (title[0] + title[2] - text[0] - text[2]).abs() < 1.0,
            "{title:?} vs {text:?}"
        );
        let marker = rect(&rt, "comment-marker");
        let panel = rect(&rt, "panel");
        assert!(marker[0] + marker[2] <= panel[0] + panel[2]);
    }
}

#[test]
fn property_header_controls_are_centered_on_their_row() {
    let mut rt = runtime();
    tap(&mut rt, "nav-roadmap");
    for scale in [1.0, 1.5] {
        rt.set_system_text_scale(scale);
        settle(&mut rt);
        let head = rect(&rt, "db-head");
        for key in ["db-col-0", "db-col-1", "db-col-add"] {
            let col = rect(&rt, key);
            assert!(
                (head[1] + head[3] / 2.0 - col[1] - col[3] / 2.0).abs() < 0.5,
                "{key} {col:?} vs {head:?}"
            );
        }
    }
}

#[test]
fn settings_and_comments_controls_are_aligned_and_operable() {
    let mut rt = runtime();
    rt.update(|s, _| s.open_settings());
    settle(&mut rt);
    let controls = rt
        .elements()
        .into_iter()
        .filter(|e| e.key.as_deref() == Some("setting-control"))
        .collect::<Vec<_>>();
    assert_eq!(controls.len(), 10);
    let done = rect(&rt, "settings-done");
    let [x, y, w, h] = rect(&rt, "settings-detail");
    for entry in controls {
        let c = entry.rect;
        assert!((c[0] + c[2] - (x + w - 35.)).abs() < 1.0);
        assert!(
            c[1] > done[1] + done[3] && c[1] + c[3] <= y + h,
            "{c:?} beyond {h}"
        );
    }
    tap(&mut rt, "settings-done");
    tap(&mut rt, "comments-toggle");
    tap(&mut rt, "comment-draft");
    type_text(&mut rt, "Ready to review");
    let send = rect(&rt, "comment-send");
    let input = rect(&rt, "comment-draft");
    assert!((send[1] + send[3] / 2. - input[1] - input[3] / 2.).abs() < 1.);
    tap(&mut rt, "comment-send");
    assert!(
        matches!(&rt.state.comments["home"],Comments::Ready(v) if v.last().unwrap().text.to_plain()=="Ready to review")
    );
    tap(&mut rt, "comments-close");
    assert!(!rt.state.comments_pane.is_open());
}

#[test]
fn view_picker_keeps_the_chosen_layout_in_sight_on_a_small_screen() {
    let mut rt = small_screen();
    tap(&mut rt, "nav-roadmap");
    tap(&mut rt, "views-more");
    tap(&mut rt, "views-overflow-item-v-items");
    assert_eq!(rt.state.db.view.as_deref(), Some("v-items"));
    let active = rect(&rt, "view-v-items");
    let pick = rect(&rt, "views-more");
    assert!(active[0] + active[2] <= pick[0] + 0.5);
    assert!(pick[0] + pick[2] <= 720.);
    tap(&mut rt, "views-more");
    press(&mut rt, Key::Escape, false);
    assert!(rt.state.menu.is_none());
}

#[test]
fn the_compact_board_shows_whole_lanes_and_keeps_more_available() {
    let mut rt = small_screen();
    tap(&mut rt, "nav-roadmap");
    tap(&mut rt, "view-v-board");
    let [x, _, w, _] = rect(&rt, "db-bar");
    let second = rect(&rt, "lane-In progress");
    assert!(
        (second[0] + second[2] - x - w).abs() < 1.0,
        "{second:?} for {w} points"
    );
    let third = rect(&rt, "lane-Done");
    assert!(third[0] >= x + w);
}

#[test]
fn the_block_quote_wraps_inside_comments_at_large_text_sizes() {
    let mut rt = small_screen();
    rt.set_system_text_scale(1.5);
    rt.update(|s, tx| s.comment_on_block("h-t3", tx));
    settle(&mut rt);
    let [x, _, w, _] = rect(&rt, "comment-quote");
    let [at, _, width, height] = rect(&rt, "comment-quote-text");
    assert!(
        at >= x && at + width <= x + w + 0.5 && height > 30.,
        "text must wrap within its column"
    );
}

#[test]
fn the_initial_compact_table_stops_at_a_column_boundary() {
    let mut rt = small_screen();
    tap(&mut rt, "nav-roadmap");
    let [x, _, w, _] = rect(&rt, "db-table-scroll");
    let col = rect(&rt, "db-col-1");
    assert!(
        (col[0] + col[2] - x - w).abs() < 0.5,
        "{col:?} for {w} points"
    );
}

#[test]
fn the_language_picker_scrolls_through_all_choices_and_keeps_search_in_view() {
    let mut rt = open_journal();
    tap(&mut rt, "lang-menu-j10-code-trigger/lang");
    let search = rect(&rt, "lang-query");
    let list = rect(&rt, "lang-list");
    assert!(
        rt.find("lang-rust").is_some(),
        "The unfiltered list ends too soon"
    );
    let (x, y) = rt.find("lang-list").unwrap();
    for _ in 0..16 {
        rt.wheel(x, y, -240.0);
        rt.frame(1. / 60.);
    }
    settle(&mut rt);
    assert_eq!(rect(&rt, "lang-query"), search);
    let last = code::LANGUAGES.last().unwrap();
    let key = format!("lang-{last}");
    let row = rect(&rt, &key);
    assert!(
        row[1] >= list[1] && row[1] + row[3] <= list[1] + list[3] + 1.,
        "Last language {row:?} outside {list:?}"
    );
    tap(&mut rt, &key);
    assert!(matches!(
        journal_block(&rt, "j10-code").kind,
        BlockKind::Code { language, .. } if language == *last
    ));
    assert!(rt.state.menu.is_none());
}

#[test]
fn toolbar_hints_point_up_to_their_buttons_and_use_the_bound_shortcut() {
    let mut rt = small_screen();
    for (key, name, shortcut) in [
        ("new-tab", "new-tab", NEW_TAB.label()),
        ("comments-toggle", "comments", COMMENTS.label()),
    ] {
        hover(&mut rt, key);
        settle(&mut rt);
        let button = rect(&rt, key);
        let elements = rt.elements();
        let tip = format!("tip-{name}-tooltip/");
        let part = |end: &str| {
            elements
                .iter()
                .find(|e| e.path.contains(&tip) && e.path.ends_with(end))
                .unwrap()
                .rect
        };
        let body = part("shown/body");
        let arrow = part("shown/arrow");
        assert!(body[0] >= 0. && body[0] + body[2] <= 720.);
        assert!(
            body[1] >= button[1] + button[3] && arrow[1] < body[1],
            "{name} pointer should face up at its button, got {arrow:?} for {body:?}"
        );
        assert!(
            elements
                .iter()
                .any(|e| e.path.contains(&tip) && e.text.as_deref() == Some(&shortcut))
        );
    }
}

#[test]
fn search_content_is_flush_with_the_frame_and_reveals_the_keyboard_selection() {
    let mut rt = small_screen();
    rt.state
        .recent
        .extend(["journal-dec-10".to_owned(), "journal-dec-09".to_owned()]);
    rt.set_system_text_scale(1.5);
    press(&mut rt, Key::Command('k'), true);
    assert_eq!(rt.state.palette_results().len(), 8);
    let query = rect(&rt, "palette-query");
    let title = rt
        .elements()
        .into_iter()
        .find(|e| e.path.contains("palette-home/") && e.text.as_deref() == Some("Home"))
        .unwrap();
    assert!(
        (title.rect[0] - query[0]).abs() < 1.,
        "Title and query insets differ"
    );
    let dialog = rect(&rt, "palette-dialog");
    let bar = rect(&rt, "palette-bar");
    let foot = rect(&rt, "palette-foot");
    assert!(
        bar[1] - dialog[1] <= 3. && dialog[1] + dialog[3] - foot[1] - foot[3] <= 3.,
        "Double inset {dialog:?} {bar:?} {foot:?}"
    );
    assert!(bar[2] >= dialog[2] - 6.);
    assert!(foot[1] + foot[3] <= 480.);
    let last = format!("palette-{}", rt.state.palette_results().last().unwrap().id);
    press(&mut rt, Key::Up, false);
    let row = rect(&rt, &last);
    assert!(row[1] + row[3] <= foot[1] + 1., "{row:?} behind {foot:?}");
    assert_eq!(rect(&rt, "palette-bar"), bar);
    assert_eq!(rect(&rt, "palette-foot"), foot);
    press(&mut rt, Key::Down, false);
    let first = rect(
        &rt,
        &format!("palette-{}", rt.state.palette_results()[0].id),
    );
    assert!(first[1] >= bar[1] + bar[3] - 1.);
    press(&mut rt, Key::Escape, false);
    assert!(rt.state.palette.is_none());
}

#[test]
fn settings_navigation_and_search_show_only_matching_controls() {
    let mut rt = small_screen();
    rt.update(|s, _| s.open_settings());
    settle(&mut rt);
    let sidebar = rect(&rt, "settings-sidebar");
    let detail = rect(&rt, "settings-detail");
    assert!((sidebar[0] + sidebar[2] - detail[0]).abs() < 1.);
    assert!(detail[0] + detail[2] <= 720.);
    for (name, control) in [
        ("appearance", "set-translucent"),
        ("pages", "set-small"),
        ("startup", "set-startup"),
        ("updates", "set-check"),
        ("workspace", "set-connect"),
    ] {
        tap(&mut rt, &format!("settings-nav-{name}"));
        assert!(rt.find(control).is_some(), "Missing {control} in {name}");
        assert_eq!(rt.find("set-wide").is_some(), name == "pages");
    }
    tap(&mut rt, "settings-search");
    type_text(&mut rt, "small text");
    assert!(rt.find("set-small").is_some() && rt.find("set-wide").is_none());
    tap(&mut rt, "set-small");
    assert!(rt.state.default_look.small);
    tap(&mut rt, "settings-search-clear");
    assert!(rt.find("set-connect").is_some());
    tap(&mut rt, "settings-nav-all");
    assert!(rt.find("set-wide").is_some());
    press(&mut rt, Key::Escape, false);
    assert!(!rt.state.settings_open);
}

#[test]
fn settings_remain_inside_the_smallest_window_at_large_text() {
    let mut rt = small_screen();
    rt.set_system_text_scale(1.5);
    rt.update(|s, _| s.open_settings());
    settle(&mut rt);
    let [x, y, w, h] = rect(&rt, "settings");
    assert!(x >= 0. && y >= 0. && x + w <= 720. && y + h <= 480.);
    let done = rect(&rt, "settings-done");
    let (a, b) = rt.find("settings-scroll").unwrap();
    for _ in 0..10 {
        rt.wheel(a, b, -140.);
        rt.frame(1. / 60.);
    }
    settle(&mut rt);
    let button = rect(&rt, "set-connect");
    assert!(button[0] + button[2] <= x + w && button[1] + button[3] <= y + h);
    assert_eq!(rect(&rt, "settings-done"), done);
    tap(&mut rt, "set-connect");
    assert!(rt.state.connect.is_some() && !rt.state.settings_open);
}

#[test]
fn appearance_tiles_apply_the_theme_and_page_preview_follows_the_controls() {
    let mut rt = small_screen();
    rt.update(|s, _| s.open_settings());
    settle(&mut rt);
    tap(&mut rt, "settings-nav-appearance");
    tap(&mut rt, "theme-light");
    assert_eq!(rt.state.theme, settings::Theme::Light);
    assert!(!rt.state.dark.get());
    tap(&mut rt, "theme-dark");
    assert!(rt.state.dark.get());
    tap(&mut rt, "theme-system");
    assert_eq!(rt.state.theme, settings::Theme::System);
    tap(&mut rt, "settings-nav-pages");
    let sample = rect(&rt, "page-sample");
    tap(&mut rt, "set-wide");
    assert!(rect(&rt, "page-sample")[2] > sample[2]);
    let size = |rt: &Runtime<App>| {
        rt.elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("sample-body"))
            .unwrap()
            .text_style
            .unwrap()
            .size
    };
    let before = size(&rt);
    tap(&mut rt, "set-small");
    assert!(size(&rt) < before);
}

#[test]
fn shortcut_and_settings_query_do_not_edit_the_underlying_page() {
    let mut rt = runtime();
    press(&mut rt, Key::Command(','), true);
    assert!(rt.state.settings_open);
    press(&mut rt, Key::Command('n'), true);
    press(&mut rt, Key::Command('k'), true);
    assert!(rt.state.palette.is_none());
    assert_eq!(rt.state.current.as_deref(), Some("home"));
    tap(&mut rt, "settings-search");
    type_text(&mut rt, "nonexistent setting");
    assert!(rt.find("settings-no-results").is_some());
    tap(&mut rt, "settings-search-clear");
    assert!(rt.find("set-small").is_some());
}

#[test]
fn a_closed_property_picker_never_builds_its_option_list() {
    let theme = notra_ui::Theme::neutral(false);
    let mut layer = vec![];
    let mut times_built = 0;
    for open in [false, true] {
        let _trigger = ui::Pop::new("picker", open).build(
            &theme,
            rune::el(),
            || {
                times_built += 1;
                rune::el()
            },
            |_: &mut App| {},
            &mut layer,
        );
        assert_eq!(times_built, usize::from(open));
        assert_eq!(layer.is_empty(), !open);
    }
}

#[test]
fn light_mode_stays_readable_over_dark_and_light_desktops() {
    let mut rt = runtime();
    rt.update(|s, _| {
        s.assume_blur = true;
        s.set_theme(settings::Theme::Light);
    });
    settle(&mut rt);
    let list = rt.elements();
    let fill = |k| {
        list.iter()
            .find(|e| e.key.as_deref() == Some(k))
            .unwrap()
            .fill
    };
    let shell = fill("shell");
    assert!(
        shell.a >= 0.88 && shell.a < 1.,
        "light sidebar opacity {}",
        shell.a
    );
    assert_eq!(fill("main-pane"), rune::Color::WHITE);
    let ink = list
        .iter()
        .find(|e| e.path.contains("/nav-journal/") && e.text.as_deref() == Some("Journal"))
        .unwrap()
        .text_color
        .unwrap();
    for bg in [rune::Color::WHITE, rune::Color::BLACK] {
        let surface = bg.mix(shell, shell.a);
        let text = surface.mix(ink, ink.a);
        let ratio = (surface.luminance() + 0.05) / (text.luminance() + 0.05);
        assert!(ratio >= 4.5, "sidebar label contrast {ratio}");
    }
    rt.update(|s, _| s.toggle_translucent());
    settle(&mut rt);
    assert_eq!(rect(&rt, "main-pane")[0], rect(&rt, "panel")[0]);
    assert_eq!(
        rt.elements()
            .iter()
            .find(|e| e.key.as_deref() == Some("shell"))
            .unwrap()
            .fill
            .a,
        1.
    );
}

#[test]
fn notices_are_notra_toasts_and_never_shift_the_document() {
    let mut rt = small_screen();
    let page = rect(&rt, "panel");
    let title = rect(&rt, "doc-title");
    rt.update(|s, tx| s.say("Couldn’t open this page.", tx.clock()));
    settle(&mut rt);
    assert!(rt.find("toast-region").is_some());
    assert_eq!(rect(&rt, "panel"), page);
    assert_eq!(rect(&rt, "doc-title"), title);
    assert!(rt.find("notice").is_none());
    assert!(
        rt.accessibility_json()
            .to_string()
            .contains("Couldn’t open this page.")
    );
    for _ in 0..400 {
        rt.frame(1. / 60.);
    }
    assert!(rt.find("toast-region").is_none());
}

// Rune's icon swap applies to every window in a process.
static STYLE_CHANGE: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[test]
fn the_icon_style_is_searchable_and_applies_across_the_app() {
    let _guard = STYLE_CHANGE.lock().unwrap();
    let mut rt = small_screen();
    rt.set_paint_keep_strict(true);
    rt.update(|s, _| s.open_settings());
    settle(&mut rt);
    tap(&mut rt, "settings-nav-appearance");
    assert!(rt.find("set-icon-style").is_some());
    let after = rect(&rt, "set-translucent");
    for style in ["outline", "solid", "two-tone"] {
        tap(&mut rt, &format!("icon-style-{style}"));
        assert_eq!(
            rt.state.prefs.get::<String>("icon_style").as_deref(),
            Some(style)
        );
        assert_eq!(rect(&rt, "set-translucent"), after);
    }
    tap(&mut rt, "settings-search");
    type_text(&mut rt, "icon style");
    assert!(rt.find("icon-style-outline").is_some());
    assert!(rt.find("set-translucent").is_none());
    tap(&mut rt, "settings-done");
    assert!(!rt.state.settings_open);
}

#[test]
fn every_control_has_three_lunicons_variants_with_distinct_cache_keys() {
    use settings::IconStyle::*;
    let mut keys = std::collections::HashSet::new();
    for (style, prefix) in [
        (TwoTone, "two-tone"),
        (Outline, "outline"),
        (Solid, "solid"),
    ] {
        for original in icons::ALL {
            let glyph = ui::styled_icon(original, style).expect("missing styled icon");
            assert!(keys.insert(glyph.name));
            let name = original.name.strip_prefix("lunicons-two-tone-").unwrap();
            assert_eq!(glyph.name, format!("lunicons-{prefix}-{name}"));
            assert_eq!(glyph.view_box(), Some([0., 0., 24., 24.]));
            assert!(glyph.body.contains("currentColor"));
            assert_eq!(glyph.body.contains("stroke-width=\"2\""), style == Outline);
        }
        let kit = rune::Icon::svg("kit-sidebar", "");
        let chosen = ui::styled_icon(&kit, style).unwrap();
        assert_eq!(chosen.name, format!("lunicons-{prefix}-sidebar"));
        let notra = rune::Icon::svg("notra-smile", "");
        assert_eq!(
            ui::styled_icon(&notra, style).unwrap().name,
            format!("lunicons-{prefix}-emoji-smile")
        );
        assert!(ui::styled_icon(&rune::Icon::svg("custom-page-art", ""), style).is_none());
    }
    assert_eq!(keys.len(), icons::ALL.len() * 3);
}

#[test]
fn the_icon_picker_accepts_arrow_keys_and_keeps_a_single_selection() {
    let _guard = STYLE_CHANGE.lock().unwrap();
    use settings::IconStyle;
    let mut rt = small_screen();
    rt.set_paint_keep_strict(true);
    rt.set_system_text_scale(1.5);
    rt.update(|s, _| s.open_settings());
    settle(&mut rt);
    tap(&mut rt, "settings-nav-appearance");
    assert_eq!(rt.state.icon_style, IconStyle::TwoTone);
    rt.update(|_, tx| tx.focus("icon-style-two-tone", true));
    settle(&mut rt);
    for (key, selected) in [
        (Key::Left, IconStyle::Outline),
        (Key::Right, IconStyle::TwoTone),
        (Key::Right, IconStyle::Solid),
        (Key::Left, IconStyle::TwoTone),
    ] {
        press(&mut rt, key, false);
        assert_eq!(rt.state.icon_style, selected);
        assert_eq!(
            rt.state.prefs.get::<IconStyle>("icon_style"),
            Some(selected)
        );
    }
}

#[test]
fn update_notifications_replace_progress_and_pause_while_hovered() {
    let mut rt = runtime();
    rt.update(|s, tx| {
        s.automatic_check = true;
        s.update = Update::Checking;
        s.update_toast(tx.clock());
        s.update = Update::UpToDate;
        s.update_toast(tx.clock());
    });
    settle(&mut rt);
    assert!(rt.find("toast-region").is_none());
    rt.update(|s, tx| {
        s.update = Update::Installing("1.2.3".into());
        s.update_toast(tx.clock());
    });
    settle(&mut rt);
    assert!(rt.find("update-installing").is_some());
    rt.update(|s, tx| {
        s.update = Update::Failed("No connection.".into());
        s.update_toast(tx.clock());
    });
    settle(&mut rt);
    assert!(rt.find("update-installing").is_none());
    assert_eq!(rt.state.notice.as_ref().unwrap().entries().len(), 1);
    assert!(rt.find("update-status/action").is_some());
    hover(&mut rt, "update-status");
    for _ in 0..660 {
        rt.frame(1. / 60.);
    }
    assert!(rt.find("update-status").is_some());
    rt.pointer_move(20., 20.);
    for _ in 0..660 {
        rt.frame(1. / 60.);
    }
    assert!(rt.find("toast-region").is_none());
}
