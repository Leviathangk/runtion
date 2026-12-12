use super::*;
use crate::notion::Text;

#[test]
fn calendar_survives_invalid_month() {
    let mut rt = tall();
    tap(&mut rt, "nav-roadmap");
    tap(&mut rt, "row-r4/c3/edit-Due");
    rt.paste("2001-13-01");
    settle(&mut rt);
    press(&mut rt, Key::Enter, false);
    tap(&mut rt, "view-v-calendar");
    assert!(rt.find("cal-head").is_some());
}

#[test]
fn reject_impossible_date() {
    assert!(PropValue::Text("2024-02-29".into()).to_json("date").is_ok());
    assert!(
        PropValue::Text("2026-02-29".into())
            .to_json("date")
            .is_err()
    );
}

#[test]
fn invalid_iso_mention_rejected() {
    let s = App::demo();
    assert!(
        s.mentions("2026-99-99")
            .iter()
            .all(|m| m.json["type"] != "date")
    );
}

#[test]
fn unicode_search_does_not_slice_inside_a_character() {
    let mut s = App::demo();
    s.set_block_text("h-p1", Text::plain("İstanbul 🏠"));
    s.palette = Some(Palette::new("🏠"));
    assert!(s.palette_snippet("home").is_some());
}

#[test]
fn editor_mention_filter_and_display_agree_on_leap_days_and_short_months() {
    for day in [
        "2026-00-05",
        "2026-13-05",
        "2026-04-31",
        "2026-02-29",
        "1900-02-29",
        "2026-01-00",
        "0000-01-01",
        "2026-01-32",
    ] {
        assert!(notion::parse_day(day).is_none());
        assert_eq!(notion::pretty_date(day), day);
        assert!(PropValue::Text(day.into()).to_json("date").is_err());
        assert!(
            App::demo()
                .mentions(day)
                .iter()
                .all(|m| m.json["type"] != "date")
        );
        let cell = notion::prop_cell(&serde_json::json!({"type":"date","date":{"start":day}}));
        let row = notion::Row {
            id: "r".into(),
            title: String::new(),
            icon: notion::Icon::None,
            cells: vec![cell],
        };
        assert!(
            !filters::Rule {
                column: 0,
                op: filters::Op::Is,
                value: day.into()
            }
            .passes(&row, day)
        );
    }
    for day in ["2000-02-29", "2024-02-29", "2026-04-30", "9999-12-31"] {
        assert!(notion::parse_day(day).is_some());
        assert_ne!(notion::pretty_date(day), day);
        assert!(PropValue::Text(day.into()).to_json("date").is_ok());
    }
}

#[test]
fn the_calendar_ignores_invalid_months_from_a_stale_view() {
    let mut rt = tall();
    tap(&mut rt, "nav-roadmap");
    tap(&mut rt, "view-v-calendar");
    for month in [0, 13, u32::MAX] {
        rt.update(move |s, _| s.db.month = Some((2026, month)));
        settle(&mut rt);
        assert!(rt.find("cal-head").is_some());
    }
}

#[test]
fn snippets_survive_case_expansion_combining_marks_and_long_prefixes() {
    let mut s = App::demo();
    let prefix = "İZ 🐈 ".repeat(45);
    for marker in ["e\u{301}", "🇩🇰", "👩🏽‍💻", "𐐀"] {
        s.set_block_text("h-p1", Text::plain(format!("{prefix} {marker} finish")));
        s.palette = Some(Palette::new(marker));
        let snippet = s.palette_snippet("home").unwrap();
        assert!(snippet.contains(marker), "{snippet:?}");
    }
}
