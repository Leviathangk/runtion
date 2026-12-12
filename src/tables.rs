//! Simple tables written in place, as in Notion: a cell takes typing with its formatting kept,
//! Tab and Shift+Tab step between cells, Return goes to the cell below, and a row can be added
//! under the table. Notion's API sets a table's width when it's made, so columns stay as they are.

use rune::{Key, KeyEvent, TextEdit, Tx};
use serde_json::json;

use crate::notion::{self, Block, BlockKind, NewBlock, Place, Text};
use crate::worker::Job;
use crate::{App, editor};

/// The table cell being written in, by its row's block and its column.
pub struct CellEdit {
    pub row: String,
    pub col: usize,
    pub edit: TextEdit,
    before: Text,
}

pub fn cell_key(row: &str, col: usize) -> String {
    format!("cell-{row}-{col}")
}

/// Updating any cell replaces the entire row. A fixed mention in a
/// neighboring cell would otherwise silently turn into ordinary text.
pub(crate) fn writable_row(cells: &[Text]) -> bool {
    !cells.iter().any(Text::has_fixed_content)
}

impl App {
    fn cell_text(&self, row: &str, col: usize) -> Option<Text> {
        match &self.block(row)?.kind {
            BlockKind::TableRow(cells) if writable_row(cells) => cells.get(col).cloned(),
            _ => None,
        }
    }

    /// The table that holds row `row`, and the row's place in it.
    fn table_of(&self, row: &str) -> Option<(&Block, usize)> {
        fn find<'a>(blocks: &'a [Block], row: &str) -> Option<(&'a Block, usize)> {
            blocks.iter().find_map(|b| {
                b.children
                    .iter()
                    .position(|r| r.id == row)
                    .filter(|_| matches!(b.kind, BlockKind::Table { .. }))
                    .map(|i| (b, i))
                    .or_else(|| find(&b.children, row))
            })
        }
        match &self.current_doc()?.body {
            notion::Body::Page { blocks, .. } => find(blocks, row),
            notion::Body::Database { .. } => None,
        }
    }

    /// A cell's field: its edit while it's written in, else a stand-in that takes the press.
    pub fn cell_field(&mut self, row: &str, col: usize) -> Option<&mut TextEdit> {
        if self
            .cell_edit
            .as_ref()
            .is_some_and(|c| c.row == row && c.col == col)
        {
            return self.cell_edit.as_mut().map(|c| &mut c.edit);
        }
        let here = |k: &(String, usize)| k.0 == row && k.1 == col;
        if self.cell_standin.as_ref().is_none_or(|(k, _)| !here(k)) {
            let text = self.cell_text(row, col)?;
            self.cell_standin = Some((
                (row.to_owned(), col),
                editor::to_edit(&text, self.dark.get()),
            ));
        }
        self.cell_standin.as_mut().map(|(_, e)| e)
    }

    /// A cell took focus (write in it, where it was pressed) or lost it (keep what was written).
    pub fn cell_focus(&mut self, row: &str, col: usize, focused: bool) {
        let mine = self
            .cell_edit
            .as_ref()
            .is_some_and(|c| c.row == row && c.col == col);
        if !focused {
            if mine {
                self.commit_cell();
            }
            return;
        }
        if mine || self.locked() {
            return;
        }
        self.commit_cell();
        self.commit_edit();
        self.commit_code();
        let Some(text) = self.cell_text(row, col).filter(Text::is_editable) else {
            return;
        };
        let mut edit = match self.cell_standin.take() {
            Some(((r, c), e)) if r == row && c == col => e,
            _ => {
                let mut e = editor::to_edit(&text, self.dark.get());
                let end = e.text.len();
                e.set_caret(end);
                e
            }
        };
        edit.focused = true;
        self.cell_edit = Some(CellEdit {
            row: row.to_owned(),
            col,
            before: editor::from_edit(&edit),
            edit,
        });
    }

    /// Saves the cell being written in, here and in Notion, when it changed.
    pub fn commit_cell(&mut self) {
        let Some(CellEdit {
            row,
            col,
            edit,
            before,
        }) = self.cell_edit.take()
        else {
            return;
        };
        let new = editor::from_edit(&edit);
        if new == before || self.locked() {
            return;
        }
        let Some(b) = self
            .current_blocks_mut()
            .and_then(|bs| notion::find_block_mut(bs, &row))
        else {
            return;
        };
        let BlockKind::TableRow(cells) = &mut b.kind else {
            return;
        };
        if !writable_row(cells) {
            return;
        }
        match cells.get_mut(col) {
            Some(c) if c.is_editable() && *c != new => *c = new,
            _ => return,
        }
        let body = json!({ "table_row": {
            "cells": cells.iter().map(Text::to_api).collect::<Vec<_>>(),
        } });
        self.send(Job::Patch { block: row, body });
    }

    /// Moves the caret to cell `col` of row `row`, at the end of its text.
    fn go_to_cell(&mut self, row: &str, col: usize, tx: &mut Tx) {
        self.commit_cell();
        self.cell_standin = None;
        self.cell_focus(row, col, true);
        tx.focus(cell_key(row, col), false);
    }

    /// Tab and Shift+Tab step through the cells, Return goes down (a new row under the last),
    /// and Escape keeps the cell and leaves.
    pub fn cell_key(&mut self, ev: &KeyEvent, tx: &mut Tx) -> bool {
        let Some((row, col)) = self.cell_edit.as_ref().map(|c| (c.row.clone(), c.col)) else {
            return false;
        };
        let m = ev.mods;
        let bare = !m.cmd && !m.ctrl && !m.alt;
        let Some((table, at)) = self.table_of(&row) else {
            return false;
        };
        let table_id = table.id.clone();
        let editable = |row: &Block| match &row.kind {
            BlockKind::TableRow(cells) if writable_row(cells) => {
                cells.iter().map(Text::is_editable).collect::<Vec<_>>()
            }
            _ => Vec::new(),
        };
        match ev.key {
            Key::Tab if bare => {
                let mut candidates = table.children.iter().enumerate().flat_map(|(r, b)| {
                    editable(b)
                        .into_iter()
                        .enumerate()
                        .filter_map(move |(c, ok)| ok.then_some((r, c)))
                });
                let next = if m.shift {
                    candidates.rfind(|p| *p < (at, col))
                } else {
                    candidates.find(|p| *p > (at, col))
                };
                if let Some((r, c)) = next {
                    let target = table.children[r].id.clone();
                    self.go_to_cell(&target, c, tx);
                }
                true
            }
            Key::Enter if bare && !m.shift => {
                if let Some(next) = table
                    .children
                    .iter()
                    .skip(at + 1)
                    .find(|b| editable(b).get(col) == Some(&true))
                {
                    let id = next.id.clone();
                    self.go_to_cell(&id, col, tx);
                } else if at + 1 == table.children.len() {
                    self.commit_cell();
                    if let Some(made) = self.add_table_row(&table_id) {
                        self.go_to_cell(&made, col, tx);
                    }
                }
                true
            }
            Key::Escape if bare && !m.shift => {
                self.commit_cell();
                tx.blur();
                true
            }
            _ => false,
        }
    }

    /// Adds an empty row at the bottom of table `table`, here and in Notion, and returns its id
    /// until Notion answers.
    pub fn add_table_row(&mut self, table: &str) -> Option<String> {
        if self.locked() {
            return None;
        }
        let page = self.current.clone()?;
        let temp = self.next_temp();
        let t = notion::find_block_mut(self.current_blocks_mut()?, table)?;
        let width = t
            .children
            .iter()
            .find_map(|r| match &r.kind {
                BlockKind::TableRow(cells) => Some(cells.len()),
                _ => None,
            })
            .unwrap_or(1);
        let new = NewBlock {
            width,
            ..NewBlock::of_kind("table_row", Text::default())
        };
        t.children.push(new.local(temp.clone()));
        self.send(Job::Append {
            page,
            parent: table.to_owned(),
            new,
            at: Place::End,
            temp: temp.clone(),
        });
        self.record(crate::undo::Step::Trash { id: temp.clone() });
        Some(temp)
    }
}
