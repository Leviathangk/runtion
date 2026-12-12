//! A database's properties changed from its table, as Notion's column menu changes them: add
//! one, rename it, change its type, delete it. The table changes at once, Notion gets one data
//! source update, and the database is read again after it.

use rune::{TextEdit, Tx};
use serde_json::{Value, json};

use crate::notion::{Body, Cell, Column};
use crate::worker::Job;
use crate::{App, MenuAt};

/// The types a property can be given here, with the names Notion shows for them.
pub const TYPES: &[(&str, &str)] = &[
    ("rich_text", "Text"),
    ("number", "Number"),
    ("select", "Select"),
    ("multi_select", "Multi-select"),
    ("status", "Status"),
    ("date", "Date"),
    ("checkbox", "Checkbox"),
    ("url", "URL"),
    ("email", "Email"),
    ("phone_number", "Phone"),
];

pub fn type_name(kind: &str) -> &str {
    TYPES
        .iter()
        .find(|(k, _)| *k == kind)
        .map_or(if kind == "title" { "Title" } else { kind }, |(_, n)| n)
}

#[derive(Clone, Debug, PartialEq)]
pub enum Change {
    Add { name: String, kind: String },
    Rename { column: usize, name: String },
    Retype { column: usize, kind: String },
    Delete { column: usize },
}

/// A property's definition as the API takes it, for a new property or a new type.
fn definition(kind: &str) -> Value {
    match kind {
        "number" => json!({ "number": { "format": "number" } }),
        k => json!({ k: {} }),
    }
}

/// An empty value of a property type.
fn blank(kind: &str) -> Cell {
    Cell {
        kind: kind.to_owned(),
        check: (kind == "checkbox").then_some(false),
        ..Cell::default()
    }
}

pub struct DeleteTarget {
    database: String,
    source: String,
    pub column: Column,
}

impl Change {
    /// The data source update's `properties` that makes this change.
    pub fn to_json(&self, columns: &[Column]) -> Option<Value> {
        let key = |i: usize| {
            columns.get(i).map(|c| {
                if c.id.is_empty() {
                    c.name.clone()
                } else {
                    c.id.clone()
                }
            })
        };
        let (name, def) = match self {
            Change::Add { name, kind } => (name.clone(), definition(kind)),
            Change::Rename { column, name } => (key(*column)?, json!({ "name": name })),
            Change::Retype { column, kind } => (key(*column)?, definition(kind)),
            Change::Delete { column } => (key(*column)?, Value::Null),
        };
        Some(json!({ name: def }))
    }
}

/// Where each column of `old` is in `new`, by its ID, else by its name.
pub fn moved(old: &[Column], new: &[Column]) -> Vec<Option<usize>> {
    old.iter()
        .map(|c| {
            new.iter()
                .position(|n| !c.id.is_empty() && n.id == c.id)
                .or_else(|| new.iter().position(|n| n.name == c.name))
        })
        .collect()
}

impl App {
    /// The open database's columns.
    fn db_columns(&self) -> &[Column] {
        match self.current_doc().map(|d| &d.body) {
            Some(Body::Database { columns, .. }) => columns,
            _ => &[],
        }
    }

    /// Changes the open database's properties here and in Notion.
    pub fn change_schema(&mut self, change: Change) {
        if self.locked() {
            return;
        }
        let Some(db) = self.current.clone() else {
            return;
        };
        let local = self.is_local();
        let Some(Body::Database {
            columns,
            rows,
            source,
            ..
        }) = self.docs.get_mut(&db).map(|d| &mut d.body)
        else {
            return;
        };
        let Some(props) = change.to_json(columns) else {
            return;
        };
        let source = source.clone();
        match &change {
            Change::Add { name, kind } => {
                columns.push(Column {
                    id: if local {
                        crate::local::new_id()
                    } else {
                        String::new()
                    },
                    name: name.clone(),
                    kind: kind.clone(),
                    options: Vec::new(),
                });
                for r in rows.iter_mut() {
                    r.cells.resize(columns.len() - 1, Cell::default());
                    r.cells.push(blank(kind));
                }
            }
            Change::Rename { column, name } => {
                if let Some(c) = columns.get_mut(*column) {
                    c.name.clone_from(name);
                }
            }
            Change::Retype { column, kind } => {
                if let Some(c) = columns.get_mut(*column) {
                    c.kind.clone_from(kind);
                    c.options.clear();
                }
                for cell in rows.iter_mut().filter_map(|r| r.cells.get_mut(*column)) {
                    let text = if cell.check.is_some() || kind == "checkbox" {
                        String::new()
                    } else {
                        std::mem::take(&mut cell.text)
                    };
                    *cell = Cell {
                        raw: text.clone(),
                        text,
                        ..blank(kind)
                    };
                }
            }
            Change::Delete { column } => {
                let column = *column;
                if column < columns.len() {
                    columns.remove(column);
                    for r in rows.iter_mut().filter(|r| column < r.cells.len()) {
                        r.cells.remove(column);
                    }
                }
                self.close_filter();
                self.db.rules.retain(|r| r.column != column);
                self.db.sorts.retain(|(c, _)| *c != column);
                for r in &mut self.db.rules {
                    r.column -= usize::from(r.column > column);
                }
                for (c, _) in &mut self.db.sorts {
                    *c -= usize::from(*c > column);
                }
            }
        }
        self.menu = None;
        self.reconcile_rows(&db);
        self.send(Job::Schema {
            view: self.db.view.clone(),
            db,
            source,
            props: json!(props),
        });
    }

    /// Keeps the filters and sorts on the same properties when the database comes back from
    /// Notion with its columns moved, and drops those whose property is gone.
    pub fn follow_columns(&mut self, old: &[Column], new: &[Column]) {
        let at = moved(old, new);
        let to = |i: usize| at.get(i).copied().flatten();
        if self
            .db
            .rule_open
            .is_some_and(|i| self.db.rules.get(i).and_then(|r| to(r.column)).is_none())
        {
            self.close_filter();
        }
        self.db.rules.retain_mut(|r| match to(r.column) {
            Some(n) => {
                r.column = n;
                true
            }
            None => false,
        });
        self.db.sorts.retain_mut(|(c, _)| match to(*c) {
            Some(n) => {
                *c = n;
                true
            }
            None => false,
        });
    }

    /// A column header's click: its menu, with its name ready to change.
    pub fn open_column(&mut self, i: usize, tx: &mut Tx) {
        let Some(name) = self.db_columns().get(i).map(|c| c.name.clone()) else {
            return;
        };
        let mut edit = TextEdit::new(name.as_str());
        edit.set_caret(name.len());
        edit.focused = true;
        self.col_name = edit;
        self.db.type_open = false;
        self.menu = Some(MenuAt::Column(i));
        tx.focus("col-name", false);
    }

    /// Renames the column whose menu is open to what was typed, and closes the menu.
    pub fn close_column(&mut self) {
        self.db.type_open = false;
        let Some(MenuAt::Column(i)) = self.menu.take() else {
            return;
        };
        let name = self.col_name.text.trim().to_owned();
        let taken = self
            .db_columns()
            .iter()
            .enumerate()
            .any(|(j, c)| j != i && c.name.eq_ignore_ascii_case(&name));
        let same = self.db_columns().get(i).is_none_or(|c| c.name == name);
        if !name.is_empty() && !taken && !same {
            self.change_schema(Change::Rename { column: i, name });
        }
    }

    pub fn sort_column(&mut self, i: usize, asc: bool) {
        self.close_column();
        self.db.sorts = vec![(i, asc)];
    }

    pub fn filter_column(&mut self, i: usize) {
        self.close_column();
        let kind = self
            .db_columns()
            .get(i)
            .map(|c| c.kind.clone())
            .unwrap_or_default();
        self.add_filter(i, &kind);
    }

    pub fn retype_column(&mut self, i: usize, kind: &str) {
        self.close_column();
        if self
            .db_columns()
            .get(i)
            .is_some_and(|c| c.kind != kind && c.kind != "title")
        {
            self.change_schema(Change::Retype {
                column: i,
                kind: kind.to_owned(),
            });
        }
    }

    pub fn ask_delete_column(&mut self, i: usize) {
        self.close_column();
        let Some(doc) = self.current_doc() else {
            return;
        };
        let Body::Database {
            columns, source, ..
        } = &doc.body
        else {
            return;
        };
        let Some(column) = columns.get(i).filter(|c| c.kind != "title") else {
            return;
        };
        self.confirm_prop = Some(DeleteTarget {
            database: doc.id.clone(),
            source: source.clone(),
            column: column.clone(),
        });
    }

    pub fn delete_column(&mut self) {
        let Some(target) = self.confirm_prop.take() else {
            return;
        };
        let Some(d) = self.current_doc().filter(|d| d.id == target.database) else {
            return;
        };
        let Body::Database {
            source, columns, ..
        } = &d.body
        else {
            return;
        };
        let old = &target.column;
        if source == &target.source
            && let Some(column) = columns.iter().position(|c| {
                c.kind != "title" && c.id == old.id && c.name == old.name && c.kind == old.kind
            })
        {
            self.change_schema(Change::Delete { column });
        } else {
            self.say(
                "That property changed. Reopen its menu to review the change.",
                self.now,
            );
        }
    }

    /// Keep a loaded row (including an open peek) in lockstep with its owning schema.
    /// Filtered-out pages keep their values by stable ID when their property is renamed.
    pub(crate) fn reconcile_rows(&mut self, db: &str) {
        let Some(Body::Database {
            columns,
            rows,
            source,
            ..
        }) = self.docs.get(db).map(|d| &d.body)
        else {
            return;
        };
        let mut pages = std::collections::HashSet::new();
        pages.extend(
            self.items
                .iter()
                .filter(|i| matches!(&i.parent,crate::Parent::Database(owner) if owner==db))
                .map(|i| i.id.as_str()),
        );
        let mut by_id = std::collections::HashMap::new();
        for row in rows {
            pages.insert(&row.id);
            by_id.insert(row.id.as_str(), &row.cells);
        }
        let mut changes = Vec::new();
        for id in pages {
            let Some(doc) = self.docs.get(id) else {
                continue;
            };
            if doc.row_source.as_deref().is_some_and(|id| id != source) {
                continue;
            }
            let Body::Page { props, .. } = &doc.body else {
                continue;
            };
            let new_props = columns
                .iter()
                .enumerate()
                .filter(|(_, c)| c.kind != "title")
                .map(|(i, c)| {
                    let value = by_id
                        .get(id)
                        .and_then(|cells| cells.get(i))
                        .cloned()
                        .or_else(|| {
                            let before = doc.schema.iter().find(|x| {
                                x.kind == c.kind
                                    && if c.id.is_empty() {
                                        x.name == c.name
                                    } else {
                                        x.id == c.id
                                    }
                            })?;
                            props
                                .iter()
                                .find(|(name, _)| name == &before.name)
                                .map(|(_, value)| value.clone())
                        })
                        .unwrap_or_else(|| blank(&c.kind));
                    (c.name.clone(), value)
                })
                .collect::<Vec<_>>();
            changes.push((id.to_owned(), new_props));
        }
        let columns = columns.clone();
        let source = source.clone();
        for (page, values) in changes {
            let Some(d) = self.docs.get_mut(&page) else {
                continue;
            };
            if let Body::Page { props, .. } = &mut d.body {
                *props = values;
                d.schema.clone_from(&columns);
                d.row_source = Some(source.clone());
                if let Some(title) = columns.iter().find(|c| c.kind == "title") {
                    d.title_prop.clone_from(&title.name);
                }
            }
        }
    }

    /// The explicit Create action must not choose a partially matching existing option.
    pub fn create_option(
        &mut self,
        page: Option<&str>,
        name: &str,
        multi: bool,
        current: &[String],
        now: f64,
    ) {
        if self.locked() || page.is_some_and(|id| self.read_only(id)) {
            return;
        }
        let typed = self.option_query.text.trim().to_owned();
        if typed.is_empty() {
            return;
        }
        self.add_option(page, name, &typed);
        self.submit_option(page, name, multi, current, now);
    }

    /// Return in a select menu's search, or its Create: picks the one option the search
    /// matches, else makes the typed name a new option (Notion adds it to the property when a
    /// row first takes it). Statuses only pick: their options can't be made from here.
    pub fn submit_option(
        &mut self,
        page: Option<&str>,
        name: &str,
        multi: bool,
        current: &[String],
        now: f64,
    ) {
        if self.locked() || page.is_some_and(|id| self.read_only(id)) {
            return;
        }
        let typed = self.option_query.text.trim().to_owned();
        let Some(col) = page
            .and_then(|p| self.column_of(p, name))
            .or_else(|| self.column(name))
        else {
            return;
        };
        if typed.is_empty() {
            return;
        }
        let low = typed.to_lowercase();
        let exact = col
            .options
            .iter()
            .find(|(o, _)| o.eq_ignore_ascii_case(&typed));
        let mut hits = col
            .options
            .iter()
            .filter(|(o, _)| o.to_lowercase().contains(&low));
        let pick = match (exact, hits.next(), hits.next()) {
            (Some((o, _)), _, _) | (None, Some((o, _)), None) => o.clone(),
            _ if col.kind == "status" => return,
            _ => {
                self.add_option(page, &col.name, &typed);
                typed
            }
        };
        self.option_query = TextEdit::new("");
        let value = if multi {
            let mut next = current.to_vec();
            if let Some(at) = next.iter().position(|x| *x == pick) {
                next.remove(at);
            } else {
                next.push(pick);
            }
            crate::notion::PropValue::Many(next)
        } else {
            crate::notion::PropValue::Choose(Some(pick))
        };
        self.set_prop_on(page, name, value, now);
    }

    /// Only the owning data source and its open rows share select options.
    fn add_option(&mut self, page: Option<&str>, name: &str, option: &str) {
        let Some(page) = page.or(self.current.as_deref()) else {
            return;
        };
        let Some(col) = self
            .column_of(page, name)
            .filter(|c| matches!(c.kind.as_str(), "select" | "multi_select"))
        else {
            return;
        };
        let add = |c: &mut Column| {
            if c.id == col.id
                && c.name == col.name
                && c.kind == col.kind
                && !c
                    .options
                    .iter()
                    .any(|(n, _)| n.eq_ignore_ascii_case(option))
            {
                c.options.push((option.to_owned(), None));
            }
        };
        let page = page.to_owned();
        let source = self
            .docs
            .get(&page)
            .and_then(|d| d.row_source.clone())
            .or_else(|| match &self.database_of(&page)?.body {
                Body::Database { source, .. } => Some(source.clone()),
                _ => None,
            });
        let owner = self.database_of(&page).map(|d| d.id.clone()).or_else(|| {
            match &self.item(&page)?.parent {
                crate::Parent::Database(id) => Some(id.clone()),
                _ => None,
            }
        });
        if let Some(id) = &owner
            && let Some(Body::Database {
                columns,
                source: db_source,
                ..
            }) = self.docs.get_mut(id).map(|d| &mut d.body)
            && source.as_ref().is_none_or(|s| s == db_source)
        {
            columns.iter_mut().for_each(add);
        }
        for item in &self.items {
            if matches!(&item.parent,crate::Parent::Database(db) if Some(db)==owner.as_ref())
                && let Some(doc) = self.docs.get_mut(&item.id)
                && doc
                    .row_source
                    .as_ref()
                    .is_none_or(|s| source.as_ref() == Some(s))
            {
                doc.schema.iter_mut().for_each(add);
            }
        }
        if let Some(doc) = self.docs.get_mut(&page) {
            doc.schema.iter_mut().for_each(add);
        }
    }

    /// The header's +: a new property of `kind`, named for its type as Notion names it, with
    /// its menu open to rename it.
    pub fn add_property(&mut self, kind: &str, tx: &mut Tx) {
        if self.locked() {
            return;
        }
        let base = type_name(kind).to_owned();
        let taken = |n: &str| {
            self.db_columns()
                .iter()
                .any(|c| c.name.eq_ignore_ascii_case(n))
        };
        let name = (1..)
            .map(|n| {
                if n == 1 {
                    base.clone()
                } else {
                    format!("{base} {n}")
                }
            })
            .find(|n| !taken(n))
            .unwrap_or(base);
        self.change_schema(Change::Add {
            name,
            kind: kind.to_owned(),
        });
        let last = self.db_columns().len().saturating_sub(1);
        self.open_column(last, tx);
    }
}
