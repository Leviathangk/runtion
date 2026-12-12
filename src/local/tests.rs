use super::{model::*, store::*};
use crate::{Body, Doc, Parent, notion};
use std::sync::Arc;
use std::time::Duration;

fn dir() -> std::path::PathBuf {
    std::env::temp_dir().join(format!(
        "runtion-local-{}-{}",
        crate::tests::run_id(),
        new_id()
    ))
}
fn get<T>(rx: Answer<T>) -> Result<T> {
    rx.recv_timeout(Duration::from_secs(5)).unwrap()
}
fn open(path: &std::path::Path) -> Result<(Store, Contents)> {
    get(Store::open(path.to_owned(), Arc::new(|| {}))?)
}
fn page(id: &str, title: &str) -> Page {
    Page {
        parent: Parent::Workspace,
        threads: Default::default(),
        doc: Doc {
            id: id.into(),
            title: title.into(),
            url: format!("{LINK_PREFIX}{id}"),
            icon: notion::Icon::None,
            edited: String::new(),
            cover: None,
            title_prop: "title".into(),
            row_source: None,
            schema: Vec::new(),
            body: Body::Page {
                props: vec![],
                blocks: vec![],
            },
        },
    }
}
#[test]
fn creates_a_real_sqlite_database_and_reopens_without_credentials() {
    let path = dir().join("workspace.sqlite3");
    let (db, state) = open(&path).unwrap();
    assert!(state.pages.is_empty() && state.binding.is_none());
    assert!(open(&path).is_err(), "one writer owns the library");
    let id = new_id();
    let file = new_id();
    let mut batch = Batch::default();
    let content = page(&id, "Résumé 📝 '); DROP TABLE pages; --");
    let revision = Arc::new(Revision::edit(None, &state.device, &id, Some(content), 12));
    batch.pages.insert(id.clone(), revision.clone());
    batch
        .files
        .insert(file.clone(), Arc::from(&b"attachment"[..]));
    get(db.save(Arc::new(batch))).unwrap();
    drop(db);
    assert!(
        std::fs::read(&path)
            .unwrap()
            .starts_with(b"SQLite format 3\0")
    );
    let (db, loaded) = open(&path).unwrap();
    assert_eq!(loaded.device, state.device);
    assert_eq!(loaded.pages[&id], revision);
    assert_eq!(&*get(db.file(file)).unwrap(), b"attachment");
}
#[test]
fn invalid_page_rolls_back_its_entire_batch_and_can_be_retried() {
    let (db, state) = open(&dir().join("local.db")).unwrap();
    let id = new_id();
    let file = new_id();
    let mut batch = Batch::default();
    batch.pages.insert(
        id.clone(),
        Arc::new(Revision::edit(
            None,
            &state.device,
            &id,
            Some(page("foreign", "bad")),
            6,
        )),
    );
    batch.files.insert(file.clone(), Arc::from(&b"test"[..]));
    assert!(get(db.save(Arc::new(batch))).is_err());
    assert!(get(db.file(file)).is_err());
    assert!(get(db.reload()).unwrap().pages.is_empty());
    let mut good = Batch::default();
    good.pages.insert(
        id.clone(),
        Arc::new(Revision::edit(
            None,
            &state.device,
            &id,
            Some(page(&id, "ok")),
            7,
        )),
    );
    get(db.save(Arc::new(good))).unwrap();
    assert_eq!(get(db.reload()).unwrap().pages.len(), 1);
}

#[test]
fn simultaneous_edits_keep_both_versions_in_either_order() {
    let id = new_id();
    let a = new_id();
    let b = new_id();
    let start = Revision::edit(None, &a, &id, Some(page(&id, "First")), 1);
    let ra = Arc::new(Revision::edit(
        Some(&start),
        &a,
        &id,
        Some(page(&id, "North")),
        9,
    ));
    let rb = Arc::new(Revision::edit(
        Some(&start),
        &b,
        &id,
        Some(page(&id, "South")),
        10,
    ));
    let merged = merge(&Heads::new(), [ra.clone(), rb.clone()]).unwrap();
    let reversed = merge(&Heads::new(), [rb.clone(), ra.clone()]).unwrap();
    assert_eq!(merged.conflicts, 1);
    assert_eq!(merged.pages.len(), 2);
    assert_eq!(merged.pages, reversed.pages);
    assert_eq!(merged.pages[&id].page.as_ref().unwrap().doc.title, "South");
    assert!(
        merged
            .pages
            .values()
            .any(|r| r.page.as_ref().unwrap().doc.title == "North (conflict copy)")
    );
    assert!(merge(&merged.pages, [ra, rb]).unwrap().pages.is_empty());
}
#[test]
fn a_newer_delete_wins_and_an_independent_edit_survives() {
    let id = new_id();
    let a = new_id();
    let b = new_id();
    let first = Arc::new(Revision::edit(None, &a, &id, Some(page(&id, "First")), 1));
    let delete = Arc::new(Revision::edit(Some(&first), &a, &id, None, 8));
    let edit = Arc::new(Revision::edit(
        Some(&first),
        &b,
        &id,
        Some(page(&id, "Kept")),
        5,
    ));
    let merged = merge(&Heads::new(), [first.clone(), delete.clone()]).unwrap();
    assert!(merged.pages[&id].page.is_none());
    assert!(merge(&merged.pages, [first]).unwrap().pages.is_empty());
    let latest = merge(&merged.pages, [edit]).unwrap();
    assert_eq!(latest.pages[&id].page.as_ref().unwrap().doc.title, "Kept");
    assert!(merge(&latest.pages, [delete]).unwrap().pages.is_empty());
}

use super::cloud::{Binding, Exchange, Location, Provider, Request};
use std::sync::atomic::AtomicBool;

fn exchange(db: &Store, location: Location) -> Result<Exchange> {
    let state = get(db.reload())?;
    let transfer = Request {
        database: db.path.clone(),
        pages: state.pages,
        device: state.device,
        location,
        provider: Provider::Fixture,
    }
    .exchange(&AtomicBool::new(false), |_| {})?;
    let batch = Batch {
        binding: Some(Some(transfer.binding.clone())),
        pages: transfer.pages.clone(),
        files: transfer.files.clone(),
        drafts: None,
    };
    get(db.save(Arc::new(batch)))?;
    Ok(transfer)
}
fn pull(db: &Store) -> Result<Exchange> {
    let link = get(db.reload())?
        .binding
        .ok_or("test device has no folder")?;
    exchange(db, Location::Bound(link))
}
fn select(db: &Store, folder: &std::path::Path) -> Binding {
    exchange(db, Location::Select(folder.into()))
        .unwrap()
        .binding
}
fn commit_page(db: &Store, id: &str, value: Option<Page>, time: i64, files: Files) {
    let state = get(db.reload()).unwrap();
    let rev = Revision::edit(
        state.pages.get(id).map(|v| v.as_ref()),
        &state.device,
        id,
        value,
        time,
    );
    let mut batch = Batch {
        files,
        ..Default::default()
    };
    batch.pages.insert(id.to_owned(), Arc::new(rev));
    get(db.save(Arc::new(batch))).unwrap();
}

#[test]
fn two_computers_converge_without_sharing_sqlite_files() {
    let root = dir();
    let a_path = root.join("first/a.db");
    let b_path = root.join("second/b.db");
    let (a, _) = open(&a_path).unwrap();
    let (b, _) = open(&b_path).unwrap();
    let folder = root.join("iCloud Drive");
    std::fs::create_dir(&folder).unwrap();
    let id = new_id();
    let other = new_id();
    commit_page(&a, &id, Some(page(&id, "From one")), 1, Files::new());
    commit_page(&b, &other, Some(page(&other, "From two")), 2, Files::new());
    let link = select(&a, &folder);
    assert_eq!(select(&b, &folder), link);
    assert_eq!(pull(&a).unwrap().pages.len(), 1);
    assert_eq!(
        get(a.reload()).unwrap().pages,
        get(b.reload()).unwrap().pages
    );
    assert!(pull(&b).unwrap().pages.is_empty());
    assert!(pull(&a).unwrap().pages.is_empty());
    commit_page(
        &a,
        &id,
        Some(page(&id, "From one, revised")),
        3,
        Files::new(),
    );
    commit_page(&b, &other, None, 4, Files::new());
    drop(a);
    drop(b);
    let (a, _) = open(&a_path).unwrap();
    let (b, _) = open(&b_path).unwrap();
    pull(&b).unwrap();
    pull(&a).unwrap();
    pull(&b).unwrap();
    let result = get(a.reload()).unwrap();
    assert_eq!(result.pages, get(b.reload()).unwrap().pages);
    assert!(result.pages[&other].page.is_none());
    assert_eq!(
        result.pages[&id].page.as_ref().unwrap().doc.title,
        "From one, revised"
    );
    for file in std::fs::read_dir(&link.folder).unwrap().flatten() {
        let bytes = std::fs::read(file.path()).unwrap();
        assert!(!bytes.starts_with(b"SQLite"));
        let text = String::from_utf8_lossy(&bytes);
        for excluded in [
            "NOTION_TOKEN",
            "\\\"drafts\\\"",
            "integration_secret",
            "workspace.sqlite3",
        ] {
            assert!(!text.contains(excluded));
        }
    }
}

#[test]
fn existing_sync_library_keeps_its_pages_and_attachments_after_rename() {
    let root = dir();
    let (a, state) = open(&root.join("first/a.db")).unwrap();
    let (b, _) = open(&root.join("second/b.db")).unwrap();
    let id = new_id();
    let file = new_id();
    let mut note = page(&id, "Saved before the rename");
    note.doc.url = format!("produktive://page/{id}");
    note.doc.cover = Some(format!("produktive://attachment/{file}"));
    let bytes: Arc<[u8]> = Arc::from(&b"cover"[..]);
    commit_page(
        &a,
        &id,
        Some(note),
        1,
        Files::from([(file.clone(), bytes.clone())]),
    );
    let link = select(&a, &root);
    let folder = root.join("Produktive");
    std::fs::rename(&link.folder, &folder).unwrap();
    for (current, legacy) in [
        (
            "Runtion.library".to_owned(),
            "Produktive.library".to_owned(),
        ),
        (
            format!("{}.runtion", state.device),
            format!("{}.produktive", state.device),
        ),
        (
            format!("{file}.runtionmedia"),
            format!("{file}.produktivemedia"),
        ),
    ] {
        std::fs::rename(folder.join(current), folder.join(legacy)).unwrap();
    }

    let saved = select(&b, &root);
    assert_eq!(saved.folder, folder);
    assert_eq!(saved.library, link.library);
    assert_eq!(get(b.file(file)).unwrap(), bytes);
    let pages = get(b.reload()).unwrap().pages;
    assert_eq!(
        pages[&id].page.as_ref().unwrap().item().url,
        format!("runtion://page/{id}")
    );
    assert_eq!(select(&a, &folder), saved);
    assert!(pull(&b).unwrap().pages.is_empty());
    assert!(!link.folder.exists());
}

#[test]
fn conflicting_versions_create_one_copy_across_repeated_syncs() {
    let root = dir();
    let (a, _) = open(&root.join("first/a.db")).unwrap();
    let (b, _) = open(&root.join("second/b.db")).unwrap();
    let id = new_id();
    commit_page(&a, &id, Some(page(&id, "Shared")), 1, Files::new());
    select(&a, &root);
    select(&b, &root);
    commit_page(&a, &id, Some(page(&id, "Offline edit A")), 5, Files::new());
    commit_page(&b, &id, Some(page(&id, "Offline edit B")), 9, Files::new());
    pull(&a).unwrap();
    let combined = pull(&b).unwrap();
    assert_eq!(combined.conflicts, 1);
    pull(&a).unwrap();
    for db in [&a, &b, &a, &b] {
        assert!(pull(db).unwrap().pages.is_empty());
        let pages = get(db.reload()).unwrap().pages;
        assert_eq!(pages.len(), 2);
        assert!(
            pages
                .values()
                .any(|r| r.page.as_ref().unwrap().doc.title == "Offline edit A (conflict copy)")
        );
    }
}

#[test]
fn media_must_arrive_intact_before_its_page_is_visible() {
    let root = dir();
    let (a, _) = open(&root.join("first/a.db")).unwrap();
    let (b, _) = open(&root.join("second/b.db")).unwrap();
    let id = new_id();
    let attachment = new_id();
    let mut p = page(&id, "A photograph");
    p.doc.cover = Some(format!("{FILE_PREFIX}{attachment}"));
    let payload: Arc<[u8]> = Arc::from(&b"the image belongs to this page"[..]);
    commit_page(
        &a,
        &id,
        Some(p),
        1,
        Files::from([(attachment.clone(), payload.clone())]),
    );
    let link = select(&a, &root);
    let media = link.folder.join(format!("{attachment}.runtionmedia"));
    let bytes = std::fs::read(&media).unwrap();
    std::fs::write(&media, &bytes[..19]).unwrap();
    assert!(exchange(&b, Location::Select(root.clone())).is_err());
    assert!(get(b.reload()).unwrap().pages.is_empty());
    std::fs::remove_file(&media).unwrap();
    assert!(exchange(&b, Location::Select(root.clone())).is_err());
    std::fs::write(media, bytes).unwrap();
    select(&b, &link.folder);
    assert_eq!(get(b.file(attachment)).unwrap(), payload);
    assert_eq!(
        get(a.reload()).unwrap().pages,
        get(b.reload()).unwrap().pages
    );
}

#[test]
fn a_replaced_folder_or_broken_remote_document_cannot_overwrite_the_database() {
    let root = dir();
    let (db, state) = open(&root.join("first/a.db")).unwrap();
    let id = new_id();
    commit_page(&db, &id, Some(page(&id, "Keep me")), 10, Files::new());
    let link = select(&db, &root);
    let before = get(db.reload()).unwrap();
    let doc = link.folder.join(format!("{}.runtion", state.device));
    let bytes = std::fs::read(&doc).unwrap();
    std::fs::write(&doc, b"incomplete").unwrap();
    assert!(pull(&db).is_err());
    assert_eq!(get(db.reload()).unwrap().pages, before.pages);
    assert_eq!(std::fs::read(&doc).unwrap(), b"incomplete");
    std::fs::write(&doc, &bytes).unwrap();
    std::fs::rename(&link.folder, root.join("old")).unwrap();
    std::fs::create_dir(&link.folder).unwrap();
    assert!(pull(&db).is_err());
    assert_eq!(std::fs::read_dir(link.folder).unwrap().count(), 0);
}

#[test]
fn cancellation_does_not_create_a_sync_folder() {
    let root = dir();
    let (db, state) = open(&root.join("first/a.db")).unwrap();
    let request = Request {
        database: db.path.clone(),
        device: state.device,
        pages: state.pages,
        location: Location::Select(root.clone()),
        provider: Provider::Fixture,
    };
    assert!(request.exchange(&AtomicBool::new(true), |_| {}).is_err());
    assert!(!root.join("Runtion").exists());
}

#[cfg(target_os = "macos")]
#[test]
fn macos_uses_file_coordination_and_refuses_an_ordinary_directory() {
    let root = dir();
    std::fs::create_dir_all(&root).unwrap();
    assert!(super::apple::check(&root).is_err());
    let file = root.join("coordinate.txt");
    super::apple::access(&file, true, |p| {
        std::fs::write(p, b"first").map_err(|e| e.to_string())
    })
    .unwrap();
    super::apple::access(&file, true, |p| {
        std::fs::write(p, b"second").map_err(|e| e.to_string())
    })
    .unwrap();
    let actual = super::apple::access(&file, false, |p| {
        std::fs::read(p).map_err(|e| e.to_string())
    })
    .unwrap();
    assert_eq!(actual, b"second");
}

#[test]
fn attachment_export_never_replaces_the_open_database_or_its_journal() {
    let path = dir().join("workspace.sqlite3");
    let (db, state) = open(&path).unwrap();
    let before = std::fs::read(&path).unwrap();
    for file in [
        "workspace.sqlite3",
        "workspace.sqlite3-wal",
        "workspace.sqlite3-shm",
        "workspace.lock",
        "WORKSPACE.SQLITE3",
    ] {
        assert!(export(&path, &path.with_file_name(file), b"attachment").is_err());
    }
    assert_eq!(std::fs::read(&path).unwrap(), before);
    assert_eq!(get(db.reload()).unwrap().device, state.device);
    let output = path.with_file_name("backup.txt");
    export(&path, &output, b"my file").unwrap();
    assert_eq!(std::fs::read(output).unwrap(), b"my file");
}
