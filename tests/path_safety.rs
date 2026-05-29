use codewright::safety::Workspace;
use std::fs;
use tempfile::tempdir;

#[test]
fn rejects_parent_directory_components() {
    let root = tempdir().unwrap();
    let workspace = Workspace::new(root.path()).unwrap();

    let error = workspace.resolve_existing("../outside").unwrap_err();

    assert!(error.to_string().contains(".."));
}

#[test]
fn rejects_absolute_paths_outside_root() {
    let root = tempdir().unwrap();
    let outside = tempdir().unwrap();
    let outside_file = outside.path().join("secret.txt");
    fs::write(&outside_file, "secret").unwrap();
    let workspace = Workspace::new(root.path()).unwrap();

    let error = workspace.resolve_existing(&outside_file).unwrap_err();

    assert!(error.to_string().contains("outside"));
}

#[test]
fn allows_normal_relative_paths() {
    let root = tempdir().unwrap();
    fs::create_dir(root.path().join("src")).unwrap();
    fs::write(root.path().join("src/main.rs"), "fn main() {}").unwrap();
    let workspace = Workspace::new(root.path()).unwrap();

    let resolved = workspace.resolve_existing("src/main.rs").unwrap();

    assert!(resolved.ends_with("src/main.rs"));
}

#[test]
fn yolo_allows_absolute_paths_outside_root() {
    let root = tempdir().unwrap();
    let outside = tempdir().unwrap();
    let outside_file = outside.path().join("note.txt");
    fs::write(&outside_file, "outside").unwrap();
    let workspace = Workspace::yolo(root.path()).unwrap();

    let resolved = workspace.resolve_existing(&outside_file).unwrap();

    assert_eq!(resolved, outside_file.canonicalize().unwrap());
}

#[test]
fn yolo_allows_parent_directory_components() {
    let parent = tempdir().unwrap();
    let root_path = parent.path().join("root");
    let outside_path = parent.path().join("outside");
    fs::create_dir(&root_path).unwrap();
    fs::create_dir(&outside_path).unwrap();
    fs::write(outside_path.join("note.txt"), "outside").unwrap();
    let workspace = Workspace::yolo(&root_path).unwrap();

    let resolved = workspace.resolve_existing("../outside/note.txt").unwrap();

    assert_eq!(
        resolved,
        outside_path.join("note.txt").canonicalize().unwrap()
    );
}

#[test]
#[cfg(unix)]
fn rejects_symlink_escape() {
    use std::os::unix::fs::symlink;

    let root = tempdir().unwrap();
    let outside = tempdir().unwrap();
    let outside_file = outside.path().join("secret.txt");
    fs::write(&outside_file, "secret").unwrap();
    symlink(&outside_file, root.path().join("link")).unwrap();
    let workspace = Workspace::new(root.path()).unwrap();

    let error = workspace.resolve_existing("link").unwrap_err();

    assert!(error.to_string().contains("outside"));
}
