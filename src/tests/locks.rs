use super::*;

#[test]
fn locked_page_rejects_file_drop() {
    let mut rt = runtime();
    tap(&mut rt, "more");
    tap(&mut rt, "page-menu-item-page-lock");
    assert!(rt.state.locked());
    let before = home_blocks(&rt).len();
    let path = std::env::temp_dir().join(format!("produktive-audit-{}.txt", std::process::id()));
    std::fs::write(&path, "locked").unwrap();
    let at = rt.find("doc-home").unwrap();
    rt.drop_files(vec![path.clone()], Some(at));
    settle(&mut rt);
    std::fs::remove_file(&path).unwrap();
    assert_eq!(home_blocks(&rt).len(), before);
}

#[test]
fn locked_row_rejects_property_edits() {
    let mut rt = runtime();
    tap(&mut rt, "nav-roadmap");
    tap(&mut rt, "row-r4");
    tap(&mut rt, "more");
    tap(&mut rt, "page-menu-item-page-lock");
    assert!(rt.state.locked());
    let before = roadmap_cell(&rt, "r4", 4).check;
    if rt.find("toggle-Shipped").is_some() {
        tap(&mut rt, "toggle-Shipped");
    }
    assert_eq!(roadmap_cell(&rt, "r4", 4).check, before);
}

#[test]
fn context_menu_cannot_delete_on_locked_page() {
    let mut rt = runtime();
    tap(&mut rt, "more");
    tap(&mut rt, "page-menu-item-page-lock");
    assert!(rt.state.locked());
    let (x, y) = rt.find("b-h-t3/text").unwrap();
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    settle(&mut rt);
    if rt.find("block-menu-item-block-delete").is_some() {
        tap(&mut rt, "block-menu-item-block-delete");
    }
    assert!(
        rt.state.block("h-t3").is_some(),
        "Right-click removed a block on a locked page"
    );
}
