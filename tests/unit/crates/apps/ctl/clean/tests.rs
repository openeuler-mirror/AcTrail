use super::*;
use config_core::daemon::OperatorConfig;
use std::fs;

fn config_with_resource_paths(directory: &Path, resource_section: &str) -> OperatorConfig {
    let template = OperatorConfig::default_hierarchical_template().unwrap();
    let patch_path = directory.join("patch.toml");
    let patch = format!(
        "[control]\n\
             socket_path = {socket:?}\n\
             pid_file = {pid:?}\n\
             log_path = {log:?}\n\
             \n\
             [storage.sqlite]\n\
             path = {storage:?}\n\
             \n\
             [export.snapshot]\n\
             directory = {export:?}\n\
             \n\
             [resource_profiling]\n\
             enabled = true\n\
             {resource_section}\n",
        socket = directory.join("control.sock").display().to_string(),
        pid = directory.join("actraild.pid").display().to_string(),
        log = directory.join("actraild.log").display().to_string(),
        storage = directory.join("actrail.sqlite").display().to_string(),
        export = directory.join("export").display().to_string(),
    );
    fs::write(&patch_path, patch).unwrap();
    OperatorConfig::parse(&template)
        .unwrap()
        .patch_files(&[patch_path])
        .unwrap()
}

fn create_sqlite_files(path: &Path) {
    for suffix in ["", "-wal", "-shm"] {
        fs::write(path_with_suffix(path, suffix), b"probe").unwrap();
    }
}

fn assert_sqlite_files_removed(path: &Path) {
    for suffix in ["", "-wal", "-shm"] {
        assert!(
            !path_with_suffix(path, suffix).exists(),
            "{} should have been removed",
            path_with_suffix(path, suffix).display()
        );
    }
}

#[test]
fn clean_removes_storage_sidecars_and_resource_database() {
    let directory = tempfile::tempdir().unwrap();
    let storage = directory.path().join("actrail.sqlite");
    let resource = directory.path().join("actrail-resources.sqlite");
    let config = config_with_resource_paths(
        directory.path(),
        &format!(
            "[resource_profiling.storage]\n\
                 backend = \"database\"\n\
                 \n\
                 [resource_profiling.storage.database.sqlite]\n\
                 path = {:?}\n",
            resource.display().to_string()
        ),
    );
    create_sqlite_files(&storage);
    create_sqlite_files(&resource);
    fs::create_dir_all(directory.path().join("export")).unwrap();
    fs::write(directory.path().join("export").join("old.json"), b"probe").unwrap();
    fs::write(directory.path().join("actraild.log"), b"probe").unwrap();

    run_clean(
        CleanArtifacts::from_config(&config, &directory.path().join("actraild.conf")).unwrap(),
    )
    .unwrap();

    assert_sqlite_files_removed(&storage);
    assert_sqlite_files_removed(&resource);
    assert!(!directory.path().join("export").exists());
    assert!(!directory.path().join("actraild.log").exists());
}

#[test]
fn clean_resolves_relative_resource_paths_against_the_config_directory() {
    let directory = tempfile::tempdir().unwrap();
    let resource_relative = Path::new("resources").join("actrail-resources.sqlite");
    let resource = directory.path().join(&resource_relative);
    let config = config_with_resource_paths(
        directory.path(),
        &format!(
            "[resource_profiling.storage]\n\
                 backend = \"database\"\n\
                 \n\
                 [resource_profiling.storage.database.sqlite]\n\
                 path = {:?}\n",
            resource_relative.display().to_string()
        ),
    );
    fs::create_dir_all(resource.parent().unwrap()).unwrap();
    create_sqlite_files(&resource);

    run_clean(
        CleanArtifacts::from_config(&config, &directory.path().join("actraild.conf")).unwrap(),
    )
    .unwrap();

    assert_sqlite_files_removed(&resource);
}

#[test]
fn clean_deduplicates_paths_shared_by_storage_and_resource_databases() {
    let directory = tempfile::tempdir().unwrap();
    let storage = directory.path().join("actrail.sqlite");
    let config = config_with_resource_paths(
        directory.path(),
        &format!(
            "[resource_profiling.storage]\n\
                 backend = \"database\"\n\
                 \n\
                 [resource_profiling.storage.database.sqlite]\n\
                 path = {:?}\n",
            storage.display().to_string()
        ),
    );

    let artifacts =
        CleanArtifacts::from_config(&config, &directory.path().join("actraild.conf")).unwrap();

    for suffix in ["", "-wal", "-shm"] {
        let path = path_with_suffix(&storage, suffix);
        assert_eq!(
            artifacts
                .entries
                .iter()
                .filter(|entry| entry.path == path)
                .count(),
            1,
            "{} should have one clean entry",
            path.display()
        );
    }
}

#[test]
fn clean_removes_every_hybrid_resource_database() {
    let directory = tempfile::tempdir().unwrap();
    let storage = directory.path().join("actrail.sqlite");
    let primary = directory.path().join("primary.sqlite");
    let secondary = directory.path().join("secondary.sqlite");
    let resource_section = format!(
        "[resource_profiling.storage]\n\
             backend = \"hybrid\"\n\
             \n\
             [resource_profiling.storage.hybrid]\n\
             queue_capacity_batches = 64\n\
             write_timeout_ms = 1000\n\
             \n\
             [[resource_profiling.storage.hybrid.backends]]\n\
             name = \"primary\"\n\
             backend = \"database\"\n\
             [resource_profiling.storage.hybrid.backends.database.sqlite]\n\
             path = {primary:?}\n\
             \n\
             [[resource_profiling.storage.hybrid.backends]]\n\
             name = \"secondary\"\n\
             backend = \"database\"\n\
             [resource_profiling.storage.hybrid.backends.database.sqlite]\n\
             path = {secondary:?}\n",
        primary = primary.display().to_string(),
        secondary = secondary.display().to_string(),
    );
    let config = config_with_resource_paths(directory.path(), &resource_section);
    create_sqlite_files(&storage);
    create_sqlite_files(&primary);
    create_sqlite_files(&secondary);

    run_clean(
        CleanArtifacts::from_config(&config, &directory.path().join("actraild.conf")).unwrap(),
    )
    .unwrap();

    assert_sqlite_files_removed(&storage);
    assert_sqlite_files_removed(&primary);
    assert_sqlite_files_removed(&secondary);
}
