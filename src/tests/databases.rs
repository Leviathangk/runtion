use super::*;
use crate::filters::{Op, Rule};
use crate::notion::{Cell, Icon, Row};
fn single_cell(c: Cell) -> Row {
    Row {
        id: c.text.clone(),
        title: c.text.clone(),
        icon: Icon::None,
        cells: vec![c],
    }
}

#[test]
fn switching_databases_drops_stale_view_loading() {
    let mut s = App::demo();
    s.navigate("roadmap", true);
    s.select_view("v-calendar");
    s.view_loading = true; // query_view sets this before sending its worker request.
    s.navigate("books", true);
    s.apply(
        Done::ViewRows {
            db: "roadmap".into(),
            view: "v-calendar".into(),
            rows: Ok(vec![]),
        },
        1.0,
    );
    assert!(!s.view_loading, "Another database is still shown loading");
}

#[test]
fn returning_to_a_database_keeps_view_and_rows_together() {
    let mut s = App::demo();
    s.navigate("roadmap", true);
    s.select_view("v-board");
    let Body::Database { rows, .. } = &s.current_doc().unwrap().body else {
        unreachable!()
    };
    let subset = rows[0..1].to_vec();
    s.apply(
        Done::ViewRows {
            db: "roadmap".into(),
            view: "v-board".into(),
            rows: Ok(subset),
        },
        0.0,
    );
    s.open_row("r1");
    s.go_back();
    let Body::Database { rows, .. } = &s.current_doc().unwrap().body else {
        unreachable!()
    };
    assert!(
        s.db.view.as_deref() == Some("v-board") || rows.len() == 5,
        "First tab now labels another view's rows"
    );
}

#[test]
fn failed_view_keeps_previous_selection() {
    let mut s = App::demo();
    s.navigate("roadmap", true);
    s.select_view("v-board");
    s.apply(
        Done::ViewRows {
            db: "roadmap".into(),
            view: "v-board".into(),
            rows: Err("Server unavailable".into()),
        },
        1.0,
    );
    assert_ne!(
        s.db.view.as_deref(),
        Some("v-board"),
        "View failed but tab still labels the previous results"
    );
}

#[test]
fn confirmed_delete_tracks_property_id() {
    let mut s = App::demo();
    s.navigate("roadmap", true);
    s.ask_delete_column(2);
    let mut updated = s.current_doc().unwrap().clone();
    if let Body::Database { columns, rows, .. } = &mut updated.body {
        assert_eq!(columns[2].name, "Owner");
        columns.swap(2, 3);
        for row in rows {
            row.cells.swap(2, 3);
        }
    }
    s.apply(
        Done::Opened {
            seq: 0,
            doc: updated,
        },
        1.0,
    );
    s.delete_column();
    let Body::Database { columns, .. } = &s.current_doc().unwrap().body else {
        unreachable!()
    };
    assert!(
        columns.iter().any(|c| c.name == "Due"),
        "The wrong column disappeared after reorder"
    );
}

#[test]
fn invalid_number_does_not_clear_property() {
    for val in ["NaN", "inf", "1e999"] {
        let result = PropValue::Text(val.into()).to_json("number");
        assert!(result.is_err(), "{val} produced {result:?}");
    }
}

#[test]
fn number_sort_uses_signed_decimal_values() {
    let rows = ["-5", "-10", "1.11", "1.2"].map(|v| {
        single_cell(Cell {
            kind: "number".into(),
            raw: v.into(),
            text: v.into(),
            ..Default::default()
        })
    });
    let got = filters::apply(rows.iter().collect(), &[], &[(0, true)]);
    assert_eq!(
        got.iter().map(|r| r.title.as_str()).collect::<Vec<_>>(),
        ["-10", "-5", "1.11", "1.2"]
    );
}

#[test]
fn numeric_precision_survives_loading() {
    let amount = notion::prop_cell(&serde_json::json!({"type":"number","number":0.001}));
    assert_eq!(amount.raw, "0.001");
}

#[test]
fn decimal_comma_filters_match_edited_value() {
    let mut c = Cell {
        kind: "number".into(),
        ..Default::default()
    };
    let value = PropValue::Text("2,5".into());
    assert_eq!(value.to_json("number").unwrap()["number"], 2.5);
    value.apply(&mut c, &[]);
    let rule = Rule {
        column: 0,
        op: Op::Greater,
        value: "2".into(),
    };
    assert!(rule.passes(&single_cell(c), "2"));
}

#[test]
fn two_digit_number_equality_uses_number_not_spelling() {
    let c = notion::prop_cell(&serde_json::json!({"type":"number","number":2.5}));
    let r = Rule {
        column: 0,
        op: Op::Is,
        value: "2.5".into(),
    };
    assert!(r.passes(&single_cell(c), "2.5"), "2.5 didn't match 2.50");
}

#[test]
fn date_range_edit_keeps_time_and_end() {
    let date = notion::prop_cell(
        &serde_json::json!({"type":"date","date":{"start":"2026-12-10T12:30:00+01:00","end":"2026-12-11T13:00:00+01:00"}}),
    );
    assert!(date.text.contains("Dec 11"));
    let payload = date
        .edited_value("2026-12-09")
        .unwrap()
        .to_json("date")
        .unwrap();
    assert_eq!(payload["date"]["start"], "2026-12-09T12:30:00+01:00");
    assert_eq!(payload["date"]["end"], "2026-12-11T13:00:00+01:00");
    assert!(date.edited_value("2026-12-12").is_err());
}

#[test]
fn hidden_board_properties_stay_off_cards() {
    let mut rt = runtime();
    tap(&mut rt, "nav-roadmap");
    rt.update(|s, _| {
        let Body::Database { views, .. } = &mut s.docs.get_mut("roadmap").unwrap().body else {
            unreachable!()
        };
        let v = views.iter_mut().find(|v| v.id == "v-board").unwrap();
        v.shown = vec!["name".into(), "status".into()];
        v.hidden = vec!["owner".into(), "due".into(), "shipped".into()];
    });
    settle(&mut rt);
    tap(&mut rt, "view-v-board");
    let tree = rt.accessibility_json();
    fn card_shows_hidden(tree: &serde_json::Value) -> bool {
        if tree["key"] == "card-r1" {
            return tree.to_string().contains("Lasse");
        }
        tree["children"]
            .as_array()
            .into_iter()
            .flatten()
            .any(card_shows_hidden)
    }
    assert!(tree.to_string().contains("card-r1"));
    assert!(
        !card_shows_hidden(&tree),
        "Hidden Owner is present in the board card"
    );
}

#[test]
fn inline_row_missing_from_search_can_be_opened() {
    let mut rt = tall();
    tap(&mut rt, "nav-reading");
    rt.update(|s, _| s.items.retain(|i| i.id != "bk1"));
    settle(&mut rt);
    tap(&mut rt, "row-bk1/c0");
    assert_eq!(
        rt.state.item("bk1").map(|i| &i.parent),
        Some(&Parent::Database("books".into()))
    );
    assert_eq!(rt.state.current.as_deref(), Some("bk1"));
}

#[test]
fn inline_checkbox_is_toggleable_in_place() {
    let mut rt = tall();
    tap(&mut rt, "nav-reading");
    rt.update(|s, _| {
        let Body::Database { columns, rows, .. } = &mut s.docs.get_mut("books").unwrap().body
        else {
            unreachable!()
        };
        columns[1].kind = "checkbox".into();
        for row in rows {
            row.cells[1] = Cell {
                kind: "checkbox".into(),
                check: Some(false),
                ..Default::default()
            };
        }
    });
    settle(&mut rt);
    tap(&mut rt, "row-bk1/c1/tick");
    let Body::Database { rows, .. } = &rt.state.docs["books"].body else {
        unreachable!()
    };
    assert_eq!(rows[0].cells[1].check, Some(true));
}

#[test]
fn renaming_a_column_updates_open_row_properties() {
    let mut s = App::demo();
    s.navigate("roadmap", true);
    s.open_peek("r4");
    s.change_schema(schema::Change::Rename {
        column: 2,
        name: "Assignee".into(),
    });
    let Body::Page { props, .. } = &s.docs["r4"].body else {
        unreachable!()
    };
    assert!(
        props.iter().any(|(name, _)| name == "Assignee"),
        "Peek still shows the old property name"
    );
}

#[test]
fn edited_row_uses_current_schema_after_retype() {
    let mut s = App::demo();
    s.navigate("roadmap", true);
    s.open_peek("r4");
    s.change_schema(schema::Change::Retype {
        column: 2,
        kind: "number".into(),
    });
    s.set_prop_on(Some("r4"), "Owner", PropValue::Text("1.2".into()), 0.0);
    let Body::Database { rows, .. } = &s.current_doc().unwrap().body else {
        unreachable!()
    };
    assert_eq!(
        rows[3].cells[2].text, "1.2",
        "Old row schema was used for a newly retyped column"
    );
}

#[test]
fn explicit_create_option_uses_full_typed_name() {
    let mut rt = tall();
    tap(&mut rt, "nav-roadmap");
    rt.update(|s, _| {
        let Some(Body::Database { columns, .. }) = s.docs.get_mut("roadmap").map(|d| &mut d.body)
        else {
            unreachable!()
        };
        columns[1].kind = "select".into();
        columns[1].options = vec![("Development".into(), None)];
    });
    settle(&mut rt);
    tap(
        &mut rt,
        "row-r4/c1/prop-menu-r4-Status-trigger/choose-Status",
    );
    type_text(&mut rt, "Dev");
    tap(&mut rt, "opt-create");
    assert_eq!(roadmap_cell(&rt, "r4", 1).text, "Dev");
}

#[test]
fn option_creation_does_not_affect_other_databases() {
    let mut s = App::demo();
    s.navigate("roadmap", true);
    let Some(Body::Database { columns, .. }) = s.docs.get_mut("roadmap").map(|d| &mut d.body)
    else {
        unreachable!()
    };
    columns[1].kind = "select".into();
    let mut other = s.docs["roadmap"].clone();
    other.id = "unrelated".to_owned();
    if let Body::Database { columns, .. } = &mut other.body {
        columns[1].id = "other-id".into();
    }
    s.docs.insert(other.id.clone(), other);
    s.option_query = TextEdit::new("Export approved");
    s.submit_option(Some("r4"), "Status", false, &[], 0.0);
    let opts = |id: &str| {
        let Body::Database { columns, .. } = &s.docs[id].body else {
            unreachable!()
        };
        columns[1]
            .options
            .iter()
            .any(|(n, _)| n == "Export approved")
    };
    assert!(opts("roadmap"));
    assert!(
        !opts("unrelated"),
        "A new option appeared in another database"
    );
}

#[test]
fn created_time_filters_are_chronological() {
    let c = notion::prop_cell(
        &serde_json::json!({"type":"created_time","created_time":"2026-01-02T03:04:05.000Z"}),
    );
    let rule = Rule {
        column: 0,
        op: Op::Before,
        value: "2026-12-01".into(),
    };
    assert!(rule.passes(&single_cell(c), "2026-12-01"));
}

#[test]
fn inline_property_edit_does_not_navigate() {
    let mut rt = tall();
    tap(&mut rt, "nav-reading");
    tap(&mut rt, "row-bk1/c1/edit-Author");
    assert_eq!(
        rt.state.prop_edit.as_ref().map(|p| p.name.as_str()),
        Some("Author")
    );
    assert_eq!(rt.state.current.as_deref(), Some("reading"));
}

#[test]
fn changing_the_date_updates_the_payload_and_keeps_the_zone() {
    let mut cell = notion::prop_cell(&serde_json::json!({"type":"date","date":{
        "start":"2026-12-01T10:30:00.000","end":"2026-12-12T11:30:00.000","time_zone":"Europe/Copenhagen"
    }}));
    let value = cell.edited_value("2026-12-04").unwrap();
    assert_eq!(
        value.to_json("date").unwrap()["date"]["time_zone"],
        "Europe/Copenhagen"
    );
    value.apply(&mut cell, &[]);
    assert_eq!(cell.raw, "2026-12-04T10:30:00.000");
    assert_eq!(cell.input(), "2026-12-04");
    assert_eq!(cell.text, "Dec 4, 2026 → Dec 12, 2026");
}

#[test]
fn removed_property_cannot_delete_a_different_one() {
    let mut s = App::demo();
    s.navigate("roadmap", true);
    s.ask_delete_column(2);
    if let Some(Body::Database { columns, .. }) = s.current_doc_mut().map(|d| &mut d.body) {
        columns[2].id = "different".into();
    }
    s.delete_column();
    let Body::Database { columns, .. } = &s.current_doc().unwrap().body else {
        unreachable!()
    };
    assert_eq!(columns[2].id, "different");
}

#[test]
fn a_new_option_stays_with_its_source_when_two_share_a_database() {
    let mut s = App::demo();
    s.navigate("roadmap", true);
    let Body::Database { columns, .. } = &mut s.docs.get_mut("roadmap").unwrap().body else {
        unreachable!()
    };
    columns[1].kind = "select".into();
    let mut copy = columns.clone();
    s.open_peek("r1");
    s.docs.get_mut("r1").unwrap().row_source = Some("different-source".into());
    s.docs.get_mut("r1").unwrap().schema = std::mem::take(&mut copy);
    s.option_query = TextEdit::new("Project review");
    s.submit_option(Some("r4"), "Status", false, &[], 0.0);
    assert!(
        !s.docs["r1"].schema[1]
            .options
            .iter()
            .any(|(n, _)| n == "Project review")
    );
    assert!(s.database_of("r1").is_none());
    assert!(
        s.column_of("r4", "Status")
            .unwrap()
            .options
            .iter()
            .any(|(n, _)| n == "Project review")
    );
}

#[test]
fn hidden_properties_stay_hidden_even_without_a_visible_list() {
    let mut s = App::demo();
    s.navigate("roadmap", true);
    let Body::Database { columns, views, .. } = &s.current_doc().unwrap().body else {
        unreachable!()
    };
    let mut view = views[0].clone();
    view.shown.clear();
    view.hidden = vec![columns[2].id.clone()];
    let visible = database::shown_columns(columns, Some(&view));
    assert!(!visible.contains(&2));
    assert!(visible.contains(&1));
    view.shown = vec![columns[2].id.clone()];
    assert!(database::shown_columns(&[], Some(&view)).is_empty());
}

#[test]
fn an_older_base_refresh_must_not_relabel_the_selected_subset() {
    let mut s = App::demo();
    s.navigate("roadmap", true);
    let base = s.current_doc().unwrap().clone();
    let Body::Database {
        columns,
        rows,
        source,
        ..
    } = &base.body
    else {
        unreachable!()
    };
    s.select_view("v-board");
    s.apply(
        Done::ViewLoaded {
            db: "roadmap".into(),
            view: "v-board".into(),
            source: source.clone(),
            columns: columns.clone(),
            batch: notion::RowBatch {
                rows: vec![rows[2].clone()],
                next: None,
            },
            append: false,
        },
        1.,
    );
    s.apply(Done::Opened { seq: 0, doc: base }, 2.);
    let Body::Database {
        rows, result_view, ..
    } = &s.current_doc().unwrap().body
    else {
        unreachable!()
    };
    assert_eq!(s.db.view.as_deref(), Some("v-board"));
    assert_eq!(result_view, &s.db.view);
    assert_eq!(rows.len(), 1);
}

#[test]
fn checkbox_targets_the_inline_column_when_the_owner_has_another_order() {
    let mut rt = tall();
    tap(&mut rt, "nav-reading");
    rt.update(|s, _| {
        let mut other = s.docs["books"].clone();
        other.id = "owner".into();
        s.docs.insert(other.id.clone(), other);
        s.items.iter_mut().find(|i| i.id == "bk1").unwrap().parent =
            Parent::Database("owner".into());
        let Body::Database { columns, rows, .. } = &mut s.docs.get_mut("books").unwrap().body
        else {
            unreachable!()
        };
        columns[1].kind = "checkbox".into();
        for row in rows {
            row.cells[1] = Cell {
                kind: "checkbox".into(),
                check: Some(false),
                ..Default::default()
            };
        }
    });
    settle(&mut rt);
    tap(&mut rt, "row-bk1/c1/tick");
    let Body::Database { rows, .. } = &rt.state.docs["books"].body else {
        unreachable!()
    };
    assert_eq!(rows[0].cells[1].check, Some(true));
}

#[test]
fn legacy_dates_without_range_metadata_require_a_refresh_before_writing() {
    // Older cached rows saved only the first ten characters of a date.
    let cell = Cell {
        kind: "date".into(),
        raw: "2026-03-04".into(),
        text: "Mar 4, 2026".into(),
        ..Default::default()
    };
    assert!(cell.edited_value("2026-03-05").is_err());
    let mut blank = Cell {
        kind: "date".into(),
        ..Default::default()
    };
    let first = blank.edited_value("2026-03-04").unwrap();
    first.apply(&mut blank, &[]);
    let again = blank.edited_value("2026-03-05").unwrap();
    assert_eq!(
        again.to_json("date").unwrap()["date"]["start"],
        "2026-03-05"
    );
}

#[test]
fn date_range_order_uses_instants_when_offsets_differ() {
    // During the autumn clock change 02:15 at +01 can follow 02:30 at +02.
    let day = "2026-10-25";
    let c = notion::prop_cell(&serde_json::json!({"type":"date","date":{
        "start":"2026-10-24T02:30:00+02:00", "end":"2026-10-25T02:15:00+01:00"
    }}));
    let payload = c.edited_value(day).unwrap().to_json("date").unwrap();
    assert_eq!(payload["date"]["start"], "2026-10-25T02:30:00+02:00");
    let other = notion::prop_cell(&serde_json::json!({"type":"date","date":{
        "start":"2026-10-24T02:15:00+01:00","end":"2026-10-25T02:30:00+02:00"
    }}));
    assert!(other.edited_value(day).is_err());
}
