#![allow(clippy::field_reassign_with_default)] // tests build an app, then set only what they need
use super::*;

#[test]
fn test_system_entry_exclusions() {
    assert!(is_system_entry(".git", true));
    assert!(is_system_entry("node_modules", true));
    assert!(is_system_entry("__pycache__", true));
    assert!(is_system_entry("$recycle.bin", true));
    assert!(is_system_entry(".DS_Store", false));
    assert!(is_system_entry(".ds_store", false));
    assert!(is_system_entry("._photo.jpg", false));
    assert!(is_system_entry("thumbs.db", false));

    // Normal and custom hidden folders should NOT be considered system junk
    assert!(!is_system_entry("Documents", true));
    assert!(!is_system_entry(".config", true));
    assert!(!is_system_entry(".secret_archive", true));
    assert!(!is_system_entry(".hidden_photos", true));
    assert!(!is_system_entry("vacation_2024", true));
    assert!(!is_system_entry("photo.jpg", false));
}

#[test]
fn test_folder_explorer_listing_and_system_filtering() {
    let temp_dir = std::env::temp_dir().join(format!(
        "sfm_folder_test_{}_{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&temp_dir).unwrap();

    // Create normal folders, hidden folders, and system junk folders
    let normal_dir1 = temp_dir.join("Albums");
    let normal_dir2 = temp_dir.join("Invoices");
    let hidden_dir = temp_dir.join(".custom_hidden_folder");
    let sys_git = temp_dir.join(".git");
    let sys_node = temp_dir.join("node_modules");

    std::fs::create_dir_all(&normal_dir1).unwrap();
    std::fs::create_dir_all(&normal_dir2).unwrap();
    std::fs::create_dir_all(&hidden_dir).unwrap();
    std::fs::create_dir_all(&sys_git).unwrap();
    std::fs::create_dir_all(&sys_node).unwrap();

    // Add dummy files
    std::fs::write(temp_dir.join(".DS_Store"), b"junk").unwrap();
    std::fs::write(temp_dir.join("root_note.txt"), b"hello").unwrap();

    let mut app = SortwiseApp::default();
    app.explorer_dir = temp_dir.clone();
    app.explorer_view_mode = ExplorerViewMode::Folders;
    app.explorer_show_hidden = true;
    app.explorer_reload();

    let dir_names: Vec<String> = app
        .explorer_entries
        .iter()
        .filter(|e| e.is_dir)
        .map(|e| e.name.clone())
        .collect();

    // Must include normal and hidden folders
    assert!(dir_names.contains(&"Albums".to_string()));
    assert!(dir_names.contains(&"Invoices".to_string()));
    assert!(dir_names.contains(&".custom_hidden_folder".to_string()));

    // Must NOT include system junk folders or system files
    assert!(!dir_names.contains(&".git".to_string()));
    assert!(!dir_names.contains(&"node_modules".to_string()));
    assert!(!dir_names.contains(&".DS_Store".to_string()));

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[test]
fn test_folder_modal_and_carousel_navigation() {
    let temp_dir = std::env::temp_dir().join(format!(
        "sfm_carousel_test_{}_{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&temp_dir).unwrap();

    let f1 = temp_dir.join("Folder_A");
    let f2 = temp_dir.join("Folder_B");
    let f3 = temp_dir.join("Folder_C");
    std::fs::create_dir_all(&f1).unwrap();
    std::fs::create_dir_all(&f2).unwrap();
    std::fs::create_dir_all(&f3).unwrap();

    // Put files in Folder_A
    std::fs::write(f1.join("image1.png"), b"img").unwrap();
    std::fs::write(f1.join("doc1.pdf"), b"pdf").unwrap();

    let mut app = SortwiseApp::default();
    app.explorer_dir = temp_dir.clone();
    app.explorer_reload();

    // 1. Open Folder_A in modal
    app.folder_modal_open_dir(f1.clone());
    assert!(app.folder_modal_open);
    assert_eq!(app.folder_modal_path, Some(f1.clone()));
    assert_eq!(app.folder_modal_entries.len(), 2);

    // 2. Navigate Next -> Folder_B
    app.folder_modal_next();
    assert_eq!(app.folder_modal_path, Some(f2.clone()));

    // 3. Navigate Next -> Folder_C
    app.folder_modal_next();
    assert_eq!(app.folder_modal_path, Some(f3.clone()));

    // 4. Navigate Prev -> Folder_B
    app.folder_modal_prev();
    assert_eq!(app.folder_modal_path, Some(f2.clone()));

    // 5. Open in Grid -> updates explorer_dir and closes modal
    app.folder_modal_open_in_grid();
    assert!(!app.folder_modal_open);
    assert_eq!(app.explorer_dir, f2);

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[test]
fn test_queue_and_dequeue_features() {
    let mut app = SortwiseApp::default();
    let target_dir = std::env::temp_dir().join("sfm_queue_target");
    app.explorer_queues.push(FileQueue {
        name: "Sorted Photos".to_string(),
        target: target_dir,
        items: Vec::new(),
    });

    let test_folder = PathBuf::from("/Users/test/UnmanagedFolder");
    let test_file = PathBuf::from("/Users/test/UnmanagedFolder/photo.jpg");

    // 1. Test staging folder
    assert!(!app.explorer_is_in_queue(0, &test_folder));
    app.explorer_toggle_queue(0, test_folder.clone());
    assert!(app.explorer_is_in_queue(0, &test_folder));
    assert_eq!(app.explorer_queues[0].items.len(), 1);

    // 2. Test dequeuing folder
    app.explorer_toggle_queue(0, test_folder.clone());
    assert!(!app.explorer_is_in_queue(0, &test_folder));
    assert_eq!(app.explorer_queues[0].items.len(), 0);

    // 3. Test staging file
    assert!(!app.explorer_is_in_queue(0, &test_file));
    app.explorer_toggle_queue(0, test_file.clone());
    assert!(app.explorer_is_in_queue(0, &test_file));
    assert_eq!(app.explorer_queues[0].items.len(), 1);

    // 3b. Test finding queue for path & auto-selection in preview
    assert_eq!(app.explorer_find_queue_for_path(&test_file), Some(0));
    assert_eq!(app.explorer_find_queue_for_path(&PathBuf::from("/non/existent")), None);
    app.explorer_preview_queue_pick = None;
    app.explorer_open_preview(test_file.clone());
    assert_eq!(app.explorer_preview_queue_pick, Some(0));

    // 4. Test explicit remove
    app.explorer_remove_from_queue(0, test_file.clone());
    assert!(!app.explorer_is_in_queue(0, &test_file));
    assert_eq!(app.explorer_queues[0].items.len(), 0);
}

#[test]
fn test_explorer_performance_and_epoch_invariants() {
    let mut app = SortwiseApp::default();
    let initial_epoch = app.navigation_epoch.load(std::sync::atomic::Ordering::SeqCst);
    assert!(initial_epoch >= 1);

    // Reload bumps epoch
    app.explorer_reload();
    let new_epoch = app.navigation_epoch.load(std::sync::atomic::Ordering::SeqCst);
    assert_eq!(new_epoch, initial_epoch + 1);

    // Sorting is case-insensitive and zero-alloc
    app.explorer_entries = vec![
        ExplorerEntry {
            name: "b_file.txt".to_string(),
            path: PathBuf::from("/test/b_file.txt"),
            is_dir: false,
            size: 10,
            modified: None,
        },
        ExplorerEntry {
            name: "A_folder".to_string(),
            path: PathBuf::from("/test/A_folder"),
            is_dir: true,
            size: 0,
            modified: None,
        },
        ExplorerEntry {
            name: "a_file.txt".to_string(),
            path: PathBuf::from("/test/a_file.txt"),
            is_dir: false,
            size: 20,
            modified: None,
        },
    ];
    app.explorer_sort_key = ExplorerSortKey::Name;
    app.explorer_sort_asc = true;
    app.explorer_sort_entries();

    // Folders first:
    assert!(app.explorer_entries[0].is_dir);
    assert_eq!(app.explorer_entries[0].name, "A_folder");
    // Then files sorted case-insensitively:
    assert_eq!(app.explorer_entries[1].name, "a_file.txt");
    assert_eq!(app.explorer_entries[2].name, "b_file.txt");
}

#[test]
fn test_unique_destinations_prevent_overwrites() {
    let temp = std::env::temp_dir().join(format!(
        "sfm_collision_test_{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&temp).unwrap();

    // 1. Test unique_file_dest:
    let f1 = temp.join("report.pdf");
    std::fs::write(&f1, b"original").unwrap();

    let src_file = PathBuf::from("/anywhere/report.pdf");
    let dest1 = unique_file_dest(&temp, &src_file);
    assert_eq!(dest1, temp.join("report_v2.pdf"));

    // If report_v2.pdf also exists:
    std::fs::write(&dest1, b"first collision").unwrap();
    let dest2 = unique_file_dest(&temp, &src_file);
    assert_eq!(dest2, temp.join("report_v3.pdf"));

    // 2. Test unique_moved_dir_dest:
    let d1 = temp.join("Photos");
    std::fs::create_dir_all(&d1).unwrap();

    let dest_d1 = unique_moved_dir_dest(&temp, "Photos");
    assert_eq!(dest_d1, temp.join("Photos_v2"));

    // If Photos_v2 also exists:
    std::fs::create_dir_all(&dest_d1).unwrap();
    let dest_d2 = unique_moved_dir_dest(&temp, "Photos");
    assert_eq!(dest_d2, temp.join("Photos_v3"));

    // 3. Test fast_move safety guard:
    let dummy_src = temp.join("dummy.txt");
    std::fs::write(&dummy_src, b"test").unwrap();
    let err = fast_move(&dummy_src, &f1);
    assert!(err.is_err());
    assert_eq!(err.unwrap_err().kind(), std::io::ErrorKind::AlreadyExists);

    // 4. Test fast_move_dir safety guard:
    let dummy_dir = temp.join("dummy_dir");
    std::fs::create_dir_all(&dummy_dir).unwrap();
    let err_dir = fast_move_dir(&dummy_dir, &d1);
    assert!(err_dir.is_err());
    assert_eq!(err_dir.unwrap_err().kind(), std::io::ErrorKind::AlreadyExists);

    let _ = std::fs::remove_dir_all(&temp);
}

#[test]
fn test_movable_queue_individual_and_bulk_move_with_renaming() {
    let temp = std::env::temp_dir().join(format!(
        "sfm_movable_test_{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let src_dir = temp.join("source");
    let dest_a = temp.join("Person_A");
    let dest_b = temp.join("Person_B");
    std::fs::create_dir_all(&src_dir).unwrap();
    std::fs::create_dir_all(&dest_a).unwrap();
    std::fs::create_dir_all(&dest_b).unwrap();

    // Populate source video files
    let vid1 = src_dir.join("clip1.mp4");
    let vid2 = src_dir.join("clip2.mp4");
    let vid3 = src_dir.join("clip3.mp4");
    std::fs::write(&vid1, b"video 1 content").unwrap();
    std::fs::write(&vid2, b"video 2 content").unwrap();
    std::fs::write(&vid3, b"video 3 content").unwrap();

    // Create an existing file in dest_a with the exact same name clip1.mp4
    std::fs::write(dest_a.join("clip1.mp4"), b"existing file").unwrap();

    let mut app = SortwiseApp::default();
    app.explorer_dir = src_dir.clone();

    // Register destination queues
    app.explorer_queues.push(FileQueue {
        name: "Person A".to_string(),
        target: dest_a.clone(),
        items: Vec::new(),
    });
    app.explorer_queues.push(FileQueue {
        name: "Person B".to_string(),
        target: dest_b.clone(),
        items: Vec::new(),
    });

    // 1. Stage items into movable queue
    app.toggle_movable(vid1.clone());
    app.toggle_movable(vid2.clone());
    app.toggle_movable(vid3.clone());

    assert_eq!(app.movable_items.len(), 3);
    assert!(app.is_in_movable(&vid1));
    assert!(app.is_in_movable(&vid2));
    assert!(app.is_in_movable(&vid3));

    // 2. Assign queues
    app.movable_items[0].target_queue = Some("Person A".to_string());
    app.movable_items[1].target_queue = Some("Person B".to_string());
    // item 2 left unassigned for now

    // 3. Move individual item 0 (clip1.mp4 to Person A)
    app.start_movable_move(Some(0));
    wait_for_movable_move(&mut app);
    assert_eq!(app.movable_items.len(), 2);
    assert!(!vid1.exists(), "Original file should be moved");
    // Check automatic non-destructive renaming
    assert!(dest_a.join("clip1.mp4").exists(), "Existing destination file must remain intact");
    assert!(dest_a.join("clip1_v2.mp4").exists(), "Colliding file should be automatically renamed to clip1_v2.mp4");

    // 4. Assign queue for remaining item and move bulk
    app.movable_items[1].target_queue = Some("Person B".to_string());
    app.start_movable_move(None);
    wait_for_movable_move(&mut app);
    assert_eq!(app.explorer_status.as_deref(), Some("Moved 2 item(s)."));
    assert_eq!(app.movable_items.len(), 0);
    assert!(dest_b.join("clip2.mp4").exists());
    assert!(dest_b.join("clip3.mp4").exists());

    let _ = std::fs::remove_dir_all(&temp);
}

fn files_tab_rec(path: &str) -> sortwise::recursive_files::RecursiveFile {
    sortwise::recursive_files::RecursiveFile {
        path: PathBuf::from(path),
        rel: path.to_string(),
        size: 1,
        modified: None,
    }
}

#[test]
fn files_tab_stage_goes_to_folder_queue_or_items_never_both() {
    let mut app = SortwiseApp::default();
    app.explorer_queues.push(FileQueue { name: "A".into(), target: PathBuf::from("/dest/a"), items: vec![] });
    app.explorer_queues.push(FileQueue { name: "B".into(), target: PathBuf::from("/dest/b"), items: vec![] });
    let f = PathBuf::from("/x/a.mp4");

    // Picking a queue lists the file in that folder queue (Folder queues tab).
    assert_eq!(app.explorer_files_stage(std::slice::from_ref(&f), Some("A".into())), 1);
    assert_eq!(app.explorer_queues[0].items, vec![f.clone()]);
    assert!(app.movable_items.is_empty());
    assert_eq!(app.explorer_files_stage_of(&f), FilesStage::Queue("A".into()));

    // Re-picking another queue moves it there; it is never in two queues.
    app.explorer_files_stage(std::slice::from_ref(&f), Some("B".into()));
    assert!(app.explorer_queues[0].items.is_empty());
    assert_eq!(app.explorer_queues[1].items, vec![f.clone()]);

    // No queue: goes to Items only.
    app.explorer_files_stage(std::slice::from_ref(&f), None);
    assert!(app.explorer_queues.iter().all(|q| q.items.is_empty()));
    assert_eq!(app.explorer_files_stage_of(&f), FilesStage::Item(None));

    // Unknown queue changes nothing.
    assert_eq!(app.explorer_files_stage(std::slice::from_ref(&f), Some("Nope".into())), 0);
    assert_eq!(app.explorer_files_stage_of(&f), FilesStage::Item(None));

    // Added from the preview modal (folder queue path) is seen by the Files view too.
    app.explorer_files_unstage(&f);
    assert_eq!(app.explorer_files_stage_of(&f), FilesStage::None);
    let before = app.explorer_files_staged_fingerprint();
    app.explorer_add_to_queue(0, f.clone());
    assert!(app.explorer_files_staged_set().contains(&f));
    assert_ne!(before, app.explorer_files_staged_fingerprint());
}

#[test]
fn files_tab_moved_file_leaves_list_and_folder_move_removes_children() {
    let mut app = SortwiseApp::default();
    app.explorer_files = vec![
        files_tab_rec("/x/a.mp4"),
        files_tab_rec("/x/dir/b.mp4"),
        files_tab_rec("/x/dir/c.zip"),
        files_tab_rec("/x/d.zip"),
    ];
    app.explorer_files_checked.insert(PathBuf::from("/x/a.mp4"));

    app.explorer_files_forget_path(Path::new("/x/a.mp4"), false);
    assert_eq!(app.explorer_files.len(), 3);
    assert!(!app.explorer_files_checked.contains(Path::new("/x/a.mp4")));

    // A moved folder takes every file under it with it, but not similar prefixes.
    app.explorer_files_forget_path(Path::new("/x/dir"), true);
    let left: Vec<&str> = app.explorer_files.iter().map(|f| f.rel.as_str()).collect();
    assert_eq!(left, vec!["/x/d.zip"]);
}

#[test]
fn files_tab_prune_drops_missing_and_refresh_sets_rescan() {
    let temp = std::env::temp_dir().join(format!(
        "sfm_files_prune_{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&temp).unwrap();
    let keep = temp.join("keep.zip");
    std::fs::write(&keep, b"k").unwrap();
    let mut app = SortwiseApp::default();
    app.explorer_files = vec![
        files_tab_rec(&keep.to_string_lossy()),
        files_tab_rec(&temp.join("gone.zip").to_string_lossy()),
    ];
    app.explorer_files_checked.insert(temp.join("gone.zip"));

    app.explorer_files_prune_missing();
    assert_eq!(app.explorer_files.len(), 1);
    assert!(app.explorer_files_checked.is_empty());

    app.explorer_files_refresh();
    assert!(app.explorer_files_rescan);
    let _ = std::fs::remove_dir_all(&temp);
}

fn scratch_dir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!(
        "sfm_{tag}_{}_{}",
        std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
    ));
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn moving_a_folder_into_itself_is_refused_and_nothing_is_lost() {
    let root = scratch_dir("move_into_self");
    let src = root.join("Album");
    std::fs::create_dir_all(src.join("sub")).unwrap();
    std::fs::write(src.join("a.jpg"), b"photo").unwrap();

    let err = fast_move_dir(&src, &src.join("sub").join("Album")).unwrap_err();
    assert_eq!(err.kind(), std::io::ErrorKind::InvalidInput);
    assert_eq!(std::fs::read(src.join("a.jpg")).unwrap(), b"photo");
    assert!(!src.join("sub").join("Album").exists());
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn moving_onto_an_existing_name_keeps_both_files() {
    let root = scratch_dir("keep_both");
    let src_dir = root.join("from");
    let dst_dir = root.join("to");
    std::fs::create_dir_all(&src_dir).unwrap();
    std::fs::create_dir_all(&dst_dir).unwrap();
    std::fs::write(dst_dir.join("clip.mp4"), b"already here").unwrap();
    let src = src_dir.join("clip.mp4");
    std::fs::write(&src, b"incoming").unwrap();

    let dest = unique_file_dest(&dst_dir, &src);
    assert_eq!(dest, dst_dir.join("clip_v2.mp4"));
    fast_move(&src, &dest).unwrap();
    assert_eq!(std::fs::read(dst_dir.join("clip.mp4")).unwrap(), b"already here");
    assert_eq!(std::fs::read(dst_dir.join("clip_v2.mp4")).unwrap(), b"incoming");
    assert!(!src.exists());
    let _ = std::fs::remove_dir_all(&root);
}

#[cfg(unix)]
#[test]
fn unique_destinations_keep_non_utf8_names() {
    use std::os::unix::ffi::OsStrExt;
    let target = std::path::Path::new("/nonexistent_sfm_target");
    let name = std::ffi::OsStr::from_bytes(b"caf\xe9.jpg");
    let dest = unique_file_dest(target, &std::path::Path::new("/x").join(name));
    assert_eq!(dest.file_name().unwrap(), name);
    let folder = std::ffi::OsStr::from_bytes(b"f\xe9te");
    assert_eq!(unique_moved_dir_dest(target, folder).file_name().unwrap(), folder);
    assert_eq!(unique_dir_dest(target, folder).file_name().unwrap(), folder);
}

/// Drive the background Items move to completion, as the frame loop would.
fn wait_for_movable_move(app: &mut SortwiseApp) {
    let start = std::time::Instant::now();
    while app.movable_moving {
        assert!(start.elapsed() < std::time::Duration::from_secs(10), "move did not finish");
        std::thread::sleep(std::time::Duration::from_millis(5));
        app.poll_movable_move();
    }
}

#[test]
fn a_failed_items_move_stays_staged() {
    let root = scratch_dir("items_fail");
    let target = root.join("dest");
    std::fs::create_dir_all(&target).unwrap();
    let mut app = SortwiseApp::default();
    app.explorer_dir = root.clone();
    app.explorer_queues.push(FileQueue { name: "Q".into(), target: target.clone(), items: Vec::new() });
    let missing = root.join("gone.mp4");
    app.movable_items.push(MovableItem { path: missing.clone(), target_queue: Some("Q".into()) });

    app.start_movable_move(None);
    wait_for_movable_move(&mut app);
    assert_eq!(app.movable_items.len(), 1, "failed item must stay staged");
    assert!(app.explorer_status.as_deref().unwrap_or("").contains("1 failed"));
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_file_is_staged_in_only_one_place() {
    let mut app = SortwiseApp::default();
    for name in ["A", "B"] {
        app.explorer_queues.push(FileQueue { name: name.into(), target: PathBuf::from(format!("/t/{name}")), items: Vec::new() });
    }
    let f = PathBuf::from("/src/clip.mp4");
    app.toggle_movable(f.clone());
    app.explorer_add_to_queue(0, f.clone());
    assert!(app.movable_items.is_empty(), "leaves Items when queued");
    app.explorer_add_to_queue(1, f.clone());
    assert!(app.explorer_queues[0].items.is_empty(), "moved out of queue A");
    assert_eq!(app.explorer_queues[1].items, vec![f.clone()]);
    assert_eq!(app.explorer_status.as_deref(), Some("Moved “clip.mp4” from “A” to “B”."));
}

fn wait_for_extract(app: &mut SortwiseApp) {
    let start = std::time::Instant::now();
    while app.extract_rx.is_some() {
        assert!(start.elapsed() < std::time::Duration::from_secs(10), "extract did not finish");
        std::thread::sleep(std::time::Duration::from_millis(5));
        app.poll_extract();
    }
}

#[test]
fn extracting_a_zip_never_touches_an_existing_folder_and_cleans_up_on_failure() {
    let root = scratch_dir("unzip");
    std::fs::create_dir_all(root.join("src")).unwrap();
    std::fs::write(root.join("src").join("a.txt"), b"hello").unwrap();
    let zip = root.join("photos.zip");
    let ok = std::process::Command::new("/usr/bin/zip")
        .current_dir(root.join("src"))
        .arg("-q")
        .arg(&zip)
        .arg("a.txt")
        .status()
        .unwrap();
    assert!(ok.success());
    // A folder with the archive's name already exists: it must stay untouched.
    std::fs::create_dir_all(root.join("photos")).unwrap();
    std::fs::write(root.join("photos").join("mine.txt"), b"keep").unwrap();

    let mut app = SortwiseApp::default();
    app.explorer_dir = root.clone();
    app.explorer_extract_zip(&zip);
    wait_for_extract(&mut app);
    let banner = app.extract_banner.clone().expect("extract succeeded");
    assert_eq!(banner.dest, root.join("photos_2"));
    assert_eq!(std::fs::read(root.join("photos_2").join("a.txt")).unwrap(), b"hello");
    assert_eq!(std::fs::read(root.join("photos").join("mine.txt")).unwrap(), b"keep");

    // A broken archive fails and leaves no half-made folder behind.
    let bad = root.join("broken.zip");
    std::fs::write(&bad, b"not a zip").unwrap();
    app.extract_banner = None;
    app.explorer_extract_zip(&bad);
    wait_for_extract(&mut app);
    assert!(app.extract_banner.is_none());
    assert!(!root.join("broken").exists());
    assert!(bad.exists(), "the archive itself is never touched");
    let _ = std::fs::remove_dir_all(&root);
}

/// Real cross-volume moves onto a FAT32 disk image (rename fails, copy fallback runs).
/// macOS only; needs `hdiutil`. Run: cargo test --bin sortwise cross_volume -- --ignored
#[cfg(target_os = "macos")]
#[test]
#[ignore]
fn cross_volume_moves_copy_then_delete_and_keep_both_on_collision() {
    let root = scratch_dir("xvol");
    let dmg = root.join("vol.dmg");
    let mnt = root.join("mnt");
    std::fs::create_dir_all(&mnt).unwrap();
    let run = |args: &[&str]| {
        let ok = std::process::Command::new("hdiutil").args(args).status().unwrap();
        assert!(ok.success(), "hdiutil {args:?}");
    };
    run(&["create", "-quiet", "-size", "40m", "-fs", "MS-DOS FAT32", "-volname", "SFMX", dmg.to_str().unwrap()]);
    run(&["attach", "-quiet", "-nobrowse", "-mountpoint", mnt.to_str().unwrap(), dmg.to_str().unwrap()]);

    let result = std::panic::catch_unwind(|| {
        let src = root.join("src");
        std::fs::create_dir_all(src.join("Trip/day1")).unwrap();
        let data: Vec<u8> = (0u8..=255).cycle().take(3 * 1024 * 1024).collect();
        std::fs::write(src.join("clip.mp4"), &data).unwrap();
        std::fs::write(src.join("Trip/day1/a.jpg"), b"photo-a").unwrap();
        std::fs::write(mnt.join("clip.mp4"), b"already on the drive").unwrap();

        // File: lands as clip_v2.mp4, existing file untouched, source removed.
        assert!(move_into_dir(&src.join("clip.mp4"), &mnt));
        assert_eq!(std::fs::read(mnt.join("clip.mp4")).unwrap(), b"already on the drive");
        assert_eq!(std::fs::read(mnt.join("clip_v2.mp4")).unwrap(), data);
        assert!(!src.join("clip.mp4").exists());

        // Folder: copied recursively, then the source is removed.
        assert!(move_into_dir(&src.join("Trip"), &mnt));
        assert_eq!(std::fs::read(mnt.join("Trip/day1/a.jpg")).unwrap(), b"photo-a");
        assert!(!src.join("Trip").exists());
    });

    run(&["detach", "-quiet", mnt.to_str().unwrap()]);
    let _ = std::fs::remove_dir_all(&root);
    if let Err(e) = result {
        std::panic::resume_unwind(e);
    }
}

#[test]
fn moved_names_get_a_suffix_only_on_collision() {
    let root = scratch_dir("vnames");
    let from = root.join("from");
    let to = root.join("to");
    std::fs::create_dir_all(&from).unwrap();
    std::fs::create_dir_all(&to).unwrap();
    let mut landed = Vec::new();
    for body in ["one", "two", "three"] {
        std::fs::write(from.join("README"), body).unwrap();
        std::fs::create_dir_all(from.join("Album")).unwrap();
        std::fs::write(from.join("Album").join("x"), body).unwrap();
        landed.push(move_item(&from.join("README"), &to).unwrap());
        landed.push(move_item(&from.join("Album"), &to).unwrap());
    }
    let names: Vec<String> = landed.iter().map(|p| p.file_name().unwrap().to_string_lossy().into()).collect();
    assert_eq!(names, ["README", "Album", "README_v2", "Album_v2", "README_v3", "Album_v3"]);
    assert_eq!(std::fs::read(to.join("README")).unwrap(), b"one");
    assert_eq!(std::fs::read(to.join("README_v3")).unwrap(), b"three");
    assert_eq!(std::fs::read(to.join("Album_v2").join("x")).unwrap(), b"two");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn publishing_never_replaces_an_existing_file_or_folder() {
    let root = scratch_dir("noclobber");
    std::fs::write(root.join("a"), b"incoming").unwrap();
    std::fs::write(root.join("b"), b"existing").unwrap();
    std::fs::create_dir_all(root.join("empty")).unwrap();
    std::fs::create_dir_all(root.join("dir")).unwrap();
    for (src, dst) in [("a", "b"), ("dir", "empty")] {
        let err = rename_no_replace(&root.join(src), &root.join(dst)).unwrap_err();
        assert_eq!(err.kind(), std::io::ErrorKind::AlreadyExists);
        assert!(root.join(src).exists());
    }
    // The same holds when a file appears while a cross-volume copy is running.
    let dst = root.join("late");
    let err = copy_then_publish(&root.join("a"), &dst, |from, to| {
        std::fs::copy(from, to)?;
        std::fs::write(root.join("late"), b"someone else")
    })
    .unwrap_err();
    assert_eq!(err.kind(), std::io::ErrorKind::AlreadyExists);
    assert_eq!(std::fs::read(&dst).unwrap(), b"someone else");
    assert_eq!(std::fs::read(root.join("a")).unwrap(), b"incoming");
    assert_eq!(std::fs::read(root.join("b")).unwrap(), b"existing");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_failed_copy_leaves_nothing_behind_and_keeps_the_source() {
    let root = scratch_dir("copyfail");
    std::fs::write(root.join("a"), b"keep").unwrap();
    let out = root.join("out");
    std::fs::create_dir_all(&out).unwrap();
    let result = copy_then_publish(&root.join("a"), &out.join("a"), |_, to| {
        std::fs::write(to, b"half")?;
        Err(std::io::Error::other("disk full"))
    });
    assert!(result.is_err());
    assert_eq!(std::fs::read_dir(&out).unwrap().count(), 0);
    assert_eq!(std::fs::read(root.join("a")).unwrap(), b"keep");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn moving_into_a_missing_folder_does_not_create_it() {
    let root = scratch_dir("nodest");
    std::fs::write(root.join("a"), b"keep").unwrap();
    assert!(move_item(&root.join("a"), &root.join("gone")).is_err());
    assert!(!root.join("gone").exists());
    assert!(root.join("a").exists());
    let _ = std::fs::remove_dir_all(&root);
}

/// Read something from one pane.
fn pane<R>(app: &mut SortwiseApp, side: usize, read: impl FnOnce(&SortwiseApp) -> R) -> R {
    app.with_pane(side, |a| read(a))
}

/// Two scratch folders shown side by side.
fn dual_app(name: &str) -> (SortwiseApp, PathBuf, PathBuf) {
    let root = scratch_dir(name);
    let (left, right) = (root.join("left"), root.join("right"));
    std::fs::create_dir_all(&left).unwrap();
    std::fs::create_dir_all(&right).unwrap();
    let mut app = SortwiseApp::default();
    app.explorer_dir = left.clone();
    app.dual_ensure_loaded();
    app.dual_navigate(1, right.clone());
    (app, left, right)
}

fn wait_for_dual_move(app: &mut SortwiseApp) {
    let start = std::time::Instant::now();
    while app.dual_moving() {
        assert!(start.elapsed() < std::time::Duration::from_secs(10), "move did not finish");
        std::thread::sleep(std::time::Duration::from_millis(5));
        app.poll_dual_move();
    }
}

fn names_in(dir: &std::path::Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

#[test]
fn dual_move_takes_only_ticked_items_and_keeps_both_on_collision() {
    let (mut app, left, right) = dual_app("dual_move");
    std::fs::create_dir_all(left.join("Album")).unwrap();
    std::fs::write(left.join("Album").join("p"), b"p").unwrap();
    std::fs::write(left.join("clip.mp4"), b"incoming").unwrap();
    std::fs::write(left.join("stays.txt"), b"s").unwrap();
    std::fs::write(right.join("clip.mp4"), b"existing").unwrap();
    app.dual_reload(0);
    app.dual_reload(1);
    // Listing order: Album, clip.mp4, stays.txt.
    app.dual_toggle(0, 0, false);
    app.dual_toggle(0, 1, false);
    app.dual_start_move(0);
    wait_for_dual_move(&mut app);

    assert_eq!(names_in(&left), ["stays.txt"]);
    assert_eq!(names_in(&right), ["Album", "clip.mp4", "clip_v2.mp4"]);
    assert_eq!(std::fs::read(right.join("clip.mp4")).unwrap(), b"existing");
    assert_eq!(std::fs::read(right.join("clip_v2.mp4")).unwrap(), b"incoming");
    assert_eq!(app.explorer_status.as_deref(), Some("Moved 2 (1 renamed)"));
    assert!(app.dual_ticked(0).is_empty());
    assert_eq!(pane(&mut app, 1, |a| a.explorer_entries.len()), 3);

    // And back from right to left.
    app.dual_check_all(1, true);
    app.dual_start_move(1);
    wait_for_dual_move(&mut app);
    assert!(names_in(&right).is_empty());
    assert_eq!(names_in(&left), ["Album", "clip.mp4", "clip_v2.mp4", "stays.txt"]);
    let _ = std::fs::remove_dir_all(left.parent().unwrap());
}

#[test]
fn dual_move_blocks_staged_items_and_leaves_staging_alone() {
    let (mut app, left, right) = dual_app("dual_staged");
    std::fs::create_dir_all(left.join("has_queued")).unwrap();
    std::fs::write(left.join("has_queued").join("in.mp4"), b"q").unwrap();
    std::fs::create_dir_all(left.join("holds_target").join("Sorted")).unwrap();
    std::fs::write(left.join("item.mp4"), b"i").unwrap();
    std::fs::write(left.join("free.mp4"), b"f").unwrap();
    app.explorer_queues.push(FileQueue {
        name: "Q".into(),
        target: left.join("holds_target").join("Sorted"),
        items: vec![left.join("has_queued").join("in.mp4")],
    });
    app.movable_items.push(MovableItem { path: left.join("item.mp4"), target_queue: None });
    app.dual_reload(0);
    app.dual_check_all(0, true);
    app.dual_start_move(0);
    wait_for_dual_move(&mut app);

    assert_eq!(names_in(&right), ["free.mp4"]);
    assert_eq!(names_in(&left), ["has_queued", "holds_target", "item.mp4"]);
    assert_eq!(app.dual.failures.len(), 3);
    assert_eq!(app.dual_ticked(0).len(), 3, "blocked items stay ticked");
    assert_eq!(app.explorer_queues[0].items.len(), 1);
    assert_eq!(app.movable_items.len(), 1);
    let _ = std::fs::remove_dir_all(left.parent().unwrap());
}

#[test]
fn dual_move_plan_gives_every_block_reason() {
    use super::pane_move::{plan, BlockReason};
    let root = scratch_dir("dual_plan");
    let a = root.join("a");
    std::fs::create_dir_all(a.join("sub")).unwrap();
    std::fs::write(root.join("f"), b"f").unwrap();
    let reason = |src: &std::path::Path, dst: &std::path::Path| {
        plan(&[src.to_path_buf()], dst, &[], &[]).blocked.pop().map(|(_, r)| r)
    };
    assert_eq!(reason(&root.join("gone"), &a), Some(BlockReason::Missing));
    assert_eq!(reason(&root.join("f"), &root.join("gone")), Some(BlockReason::NoDestination));
    assert_eq!(reason(&root.join("f"), &root), Some(BlockReason::SameDir));
    assert_eq!(reason(&a, &a), Some(BlockReason::IntoSelf));
    assert_eq!(reason(&a, &a.join("sub")), Some(BlockReason::IntoSelf));
    assert_eq!(reason(&root.join("f"), &a), None);
    #[cfg(unix)]
    {
        // A link that leads back into the source must not get around the check.
        std::os::unix::fs::symlink(a.join("sub"), root.join("shortcut")).unwrap();
        assert_eq!(reason(&a, &root.join("shortcut")), Some(BlockReason::IntoSelf));
        assert_eq!(reason(&root.join("shortcut"), &a), Some(BlockReason::Unsupported));
    }
    // A queue target that does not exist yet still protects its parent folder.
    let targets = [("Q".to_string(), a.join("later").join("deeper"))];
    let blocked = plan(std::slice::from_ref(&a), &root.join("a"), &[], &targets).blocked;
    assert_eq!(blocked[0].1, BlockReason::IntoSelf);
    let other = root.join("other");
    std::fs::create_dir_all(&other).unwrap();
    let blocked = plan(std::slice::from_ref(&a), &other, &[], &targets).blocked;
    assert_eq!(blocked[0].1, BlockReason::QueueTarget("Q".into()));
    // Staged: the item itself, or a staged folder that contains it.
    let staged = [a.clone()];
    let blocked = plan(&[a.join("sub")], &other, &staged, &[]).blocked;
    assert_eq!(blocked[0].1, BlockReason::Staged);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn dual_move_waits_for_other_movers() {
    let (mut app, left, right) = dual_app("dual_busy");
    std::fs::write(left.join("a"), b"a").unwrap();
    app.dual_reload(0);
    app.dual_check_all(0, true);
    app.movable_moving = true;
    app.dual_start_move(0);
    assert!(!app.dual_moving());
    assert!(left.join("a").exists());
    assert!(names_in(&right).is_empty());
    let _ = std::fs::remove_dir_all(left.parent().unwrap());
}

#[test]
fn dual_panes_are_independent_and_ticks_follow_clicks() {
    let (mut app, left, right) = dual_app("dual_ticks");
    for n in ["a", "b", "c", "d"] {
        std::fs::write(left.join(n), n).unwrap();
    }
    app.dual_reload(0);
    app.dual_toggle(0, 0, false);
    app.dual_toggle(0, 2, true);
    assert_eq!(app.dual_ticked(0).len(), 3);
    app.dual_toggle(0, 0, false);
    assert_eq!(app.dual_ticked(0).len(), 2);

    app.dual_navigate(1, right.parent().unwrap().to_path_buf());
    assert_eq!(app.dual_dir(0), left);
    assert_eq!(app.dual_ticked(0).len(), 2);

    std::fs::remove_file(left.join("b")).unwrap();
    app.dual_reload(0);
    assert_eq!(app.dual_ticked(0).len(), 1, "vanished files lose their tick");
    app.dual_check_all(0, true);
    assert_eq!(app.dual_ticked(0).len(), 3);
    app.dual_up(0);
    assert!(app.dual_ticked(0).is_empty());
    app.dual_back(0);
    assert_eq!(app.dual_dir(0), left);
    let _ = std::fs::remove_dir_all(left.parent().unwrap());
}

#[test]
fn dual_new_folder_is_one_click_and_never_reuses_a_name() {
    let (mut app, left, right) = dual_app("dual_newfolder");
    app.dual_new_folder(1);
    std::fs::write(right.join("Untitled Folder").join("keep"), b"k").unwrap();
    app.dual_new_folder(1);
    assert_eq!(names_in(&right), ["Untitled Folder", "Untitled Folder 2"]);
    assert_eq!(names_in(&right.join("Untitled Folder")), ["keep"]);
    assert!(names_in(&left).is_empty());
    assert!(pane(&mut app, 1, |a| a.explorer_focus.is(&right.join("Untitled Folder 2"))));
    assert_eq!(pane(&mut app, 1, |a| a.explorer_entries.len()), 2);
    let _ = std::fs::remove_dir_all(left.parent().unwrap());
}

#[test]
fn going_up_lands_on_the_folder_just_left() {
    let root = scratch_dir("focus_nav");
    let deep = root.join("b").join("deep");
    std::fs::create_dir_all(&deep).unwrap();
    let mut app = SortwiseApp::default();
    app.explorer_dir = root.clone();

    app.explorer_navigate(root.join("b"));
    assert_eq!(app.explorer_focus.path, None, "a folder just entered starts at the top");
    assert!(app.explorer_focus.take_scroll());
    app.explorer_navigate(deep.clone());
    app.explorer_go_up();
    assert!(app.explorer_focus.is(&deep));
    app.explorer_go_back();
    app.explorer_go_back();
    app.explorer_go_back();
    assert_eq!(app.explorer_dir, root);
    assert!(app.explorer_focus.is(&root.join("b")));
    // Jumping several levels up lands on the first folder of the way back.
    app.explorer_navigate(deep.clone());
    app.explorer_navigate(root.clone());
    assert!(app.explorer_focus.is(&root.join("b")));

    app.dual_ensure_loaded();
    app.dual_navigate(0, root.join("b"));
    app.dual_up(0);
    assert!(pane(&mut app, 0, |a| a.explorer_focus.is(&root.join("b"))));
    app.dual_navigate(0, root.join("b"));
    app.dual_back(0);
    assert!(pane(&mut app, 0, |a| a.explorer_focus.is(&root.join("b"))));
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn folder_modal_and_preview_return_to_what_was_last_viewed() {
    let root = scratch_dir("focus_modal");
    for d in ["one/sub", "two"] {
        std::fs::create_dir_all(root.join(d)).unwrap();
    }
    std::fs::write(root.join("a.jpg"), b"a").unwrap();
    std::fs::write(root.join("b.jpg"), b"b").unwrap();
    let mut app = SortwiseApp::default();
    app.explorer_dir = root.clone();
    app.explorer_reload();

    app.folder_modal_open_dir(root.join("one"));
    app.folder_modal_open_dir(root.join("one").join("sub"));
    app.folder_modal_open_dir(root.join("one"));
    assert!(app.modal_focus.is(&root.join("one").join("sub")), "parent in the modal");
    app.folder_modal_close();
    assert!(app.explorer_focus.is(&root.join("one")));
    assert!(!app.explorer_focus.take_scroll(), "same card: the list stays put");

    app.folder_modal_open_dir(root.join("one"));
    app.folder_modal_next();
    app.folder_modal_close();
    assert!(app.explorer_focus.is(&root.join("two")));
    assert!(app.explorer_focus.take_scroll());

    app.explorer_open_preview(root.join("a.jpg"));
    app.explorer_open_preview(root.join("b.jpg"));
    app.close_explorer_preview();
    assert!(app.explorer_focus.is(&root.join("b.jpg")));
    assert!(app.explorer_focus.take_scroll());

    // A preview from somewhere else leaves the Explorer list alone.
    app.explorer_open_preview(root.join("one").join("x.jpg"));
    app.close_explorer_preview();
    assert!(app.explorer_focus.is(&root.join("b.jpg")));
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn dual_panes_keep_their_own_view_and_leave_the_explorer_alone() {
    let (mut app, left, right) = dual_app("dual_state");
    let explorer_dir = app.explorer_dir.clone();
    app.with_pane(0, |a| a.explorer_view_mode = ExplorerViewMode::Grid);
    app.with_pane(1, |a| {
        a.explorer_type_filter = ExplorerTypeFilter::Video;
        a.explorer_filter = "x".into();
    });
    assert_eq!(pane(&mut app, 0, |a| (a.explorer_view_mode, a.explorer_filter.clone())), (ExplorerViewMode::Grid, String::new()));
    assert_eq!(pane(&mut app, 1, |a| a.explorer_view_mode), ExplorerViewMode::List);
    app.dual_navigate(0, right.clone());
    app.bring_live(0);
    assert_eq!(app.explorer_dir, explorer_dir);
    assert_eq!(app.explorer_view_mode, ExplorerViewMode::List);
    let _ = std::fs::remove_dir_all(left.parent().unwrap());
}

#[test]
fn dual_move_ignores_ticks_hidden_by_a_filter() {
    let (mut app, left, right) = dual_app("dual_hidden_tick");
    std::fs::write(left.join("a.mp4"), b"v").unwrap();
    std::fs::write(left.join("b.jpg"), b"i").unwrap();
    app.dual_reload(0);
    app.dual_check_all(0, true);
    app.with_pane(0, |a| a.explorer_type_filter = ExplorerTypeFilter::Video);
    app.dual_start_move(0);
    wait_for_dual_move(&mut app);
    assert_eq!(names_in(&right), ["a.mp4"]);
    assert_eq!(names_in(&left), ["b.jpg"]);
    let _ = std::fs::remove_dir_all(left.parent().unwrap());
}
