// Tests for the corresponding production module.
use super::*;
use std::time::Instant;

#[test]
fn builds_an_empty_model_and_reuses_it_on_the_next_start() {
    let directory = tempfile::tempdir().unwrap();
    let storage_path = directory.path().join("actrail.sqlite");
    let fsm_path = directory.path().join("fsm.sqlite");
    {
        let storage = StorageConfig::sqlite_path(&storage_path);
        let _ = open_storage_backend(&storage, StorageOpenMode::ReadWrite).unwrap();
    }
    let config = FsmConfig {
        enabled: true,
        db_path: fsm_path.clone(),
        ..FsmConfig::default()
    };
    let storage = StorageConfig::sqlite_path(&storage_path);

    let service = FsmService::start(config.clone(), storage.clone()).unwrap();
    wait_until_ready(&fsm_path);
    service.shutdown();
    let status = read_status(&fsm_path);
    assert_eq!(status.state, FsmBuildState::Ready);
    assert!(!status.reused);
    assert_eq!(status.traces_total, 0);

    let service = FsmService::start(config, storage).unwrap();
    let status = read_status(&fsm_path);
    assert_eq!(status.state, FsmBuildState::Ready);
    assert!(status.reused);
    service.shutdown();
}

fn read_status(path: &std::path::Path) -> FsmBuildStatus {
    let store = FsmSqliteStore::open_read_only(path).unwrap().unwrap();
    store.read_status().unwrap().unwrap()
}

fn wait_until_ready(path: &std::path::Path) {
    let deadline = Instant::now() + std::time::Duration::from_secs(5);
    loop {
        if path.is_file()
            && let Ok(Some(store)) = FsmSqliteStore::open_read_only(path)
            && let Ok(Some(status)) = store.read_status()
        {
            match status.state {
                FsmBuildState::Ready => return,
                FsmBuildState::Error => panic!("fsm build failed: {:?}", status.error),
                FsmBuildState::Building => {}
            }
        }
        if Instant::now() >= deadline {
            panic!("fsm build did not finish in time");
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}
