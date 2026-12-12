//! Access only the iCloud Drive folder chosen in the system folder picker.
//! Coordinate each read and atomic replacement on a background thread.
use block2::StackBlock;
use objc2::rc::autoreleasepool;
use objc2_foundation::{
    NSFileCoordinator, NSFileCoordinatorReadingOptions, NSFileCoordinatorWritingOptions,
    NSFileManager, NSURL,
};
use std::cell::RefCell;
use std::path::Path;
use std::ptr::NonNull;

pub(super) fn check(folder: &Path) -> Result<(), String> {
    autoreleasepool(|_| {
        let url = NSURL::from_directory_path(folder).ok_or("Invalid folder path.")?;
        if NSFileManager::defaultManager().isUbiquitousItemAtURL(&url) {
            Ok(())
        } else {
            Err("Choose a folder inside iCloud Drive. Check that iCloud Drive is turned on in System Settings.".into())
        }
    })
}

pub(super) fn download(path: &Path) {
    autoreleasepool(|_| {
        if let Some(url) = NSURL::from_file_path(path) {
            let _ = NSFileManager::defaultManager().startDownloadingUbiquitousItemAtURL_error(&url);
        }
    });
}

pub(super) fn access<T>(
    path: &Path,
    write: bool,
    op: impl Fn(&Path) -> Result<T, String>,
) -> Result<T, String> {
    autoreleasepool(|_| {
        let url = NSURL::from_file_path(path).ok_or("Invalid iCloud file name.")?;
        let coordinator = NSFileCoordinator::new();
        let mut error = None;
        let result = RefCell::new(None);
        let work = StackBlock::new(|coordinated: NonNull<NSURL>| {
            // SAFETY: Foundation supplies the live, coordinated NSURL for the
            // duration of this synchronous accessor. No reference escapes.
            let file = unsafe { coordinated.as_ref() }.to_file_path();
            let response = file
                .as_deref()
                .ok_or_else(|| "iCloud returned an invalid file path.".to_string())
                .and_then(&op);
            *result.borrow_mut() = Some(response);
        });
        if write {
            coordinator.coordinateWritingItemAtURL_options_error_byAccessor(
                &url,
                NSFileCoordinatorWritingOptions::ForReplacing,
                Some(&mut error),
                &work,
            );
        } else {
            coordinator.coordinateReadingItemAtURL_options_error_byAccessor(
                &url,
                NSFileCoordinatorReadingOptions::WithoutChanges,
                Some(&mut error),
                &work,
            );
        }
        if let Some(error) = error {
            return Err(error.localizedDescription().to_string());
        }
        result
            .into_inner()
            .unwrap_or_else(|| Err("iCloud couldn’t coordinate access to this file.".into()))
    })
}
