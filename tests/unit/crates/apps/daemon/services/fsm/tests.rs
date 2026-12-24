// Tests for the corresponding production module.
use super::*;
use fsm_monitor::Granularity;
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

#[test]
fn config_hash_preserves_fields_list_order_and_duplicates() {
    let baseline = FsmConfig::default();
    let include_a_exclude_b = FsmConfig {
        include_kinds: vec!["kind:a".into()],
        exclude_kinds: vec!["kind:b".into()],
        ..FsmConfig::default()
    };
    let include_b_exclude_a = FsmConfig {
        include_kinds: vec!["kind:b".into()],
        exclude_kinds: vec!["kind:a".into()],
        ..FsmConfig::default()
    };
    assert_ne!(
        config_hash(&include_a_exclude_b),
        config_hash(&include_b_exclude_a)
    );

    let include_combined = FsmConfig {
        include_kinds: vec!["kind:a".into(), "kind:b".into()],
        ..FsmConfig::default()
    };
    let include_split = FsmConfig {
        include_kinds: vec!["kind:a".into()],
        exclude_kinds: vec!["kind:b".into()],
        ..FsmConfig::default()
    };
    assert_ne!(config_hash(&include_combined), config_hash(&include_split));

    let duplicated = FsmConfig {
        include_kinds: vec!["kind:a".into(), "kind:a".into()],
        ..FsmConfig::default()
    };
    assert_ne!(config_hash(&duplicated), config_hash(&baseline));

    let include_ab = FsmConfig {
        include_kinds: vec!["kind:a".into(), "kind:b".into()],
        ..FsmConfig::default()
    };
    let include_ba = FsmConfig {
        include_kinds: vec!["kind:b".into(), "kind:a".into()],
        ..FsmConfig::default()
    };
    assert_ne!(config_hash(&include_ab), config_hash(&include_ba));

    let one_pattern = FsmConfig {
        include_kinds: vec!["ab".into()],
        ..FsmConfig::default()
    };
    let two_patterns = FsmConfig {
        include_kinds: vec!["a".into(), "b".into()],
        ..FsmConfig::default()
    };
    assert_ne!(config_hash(&one_pattern), config_hash(&two_patterns));

    assert_eq!(config_hash(&baseline), config_hash(&FsmConfig::default()));
}

#[test]
fn config_hash_changes_for_every_model_affecting_field() {
    let baseline = config_hash(&FsmConfig::default());
    let variants = [
        FsmConfig {
            granularity: Granularity::Command,
            ..FsmConfig::default()
        },
        FsmConfig {
            include_kinds: vec!["kind:a".into()],
            ..FsmConfig::default()
        },
        FsmConfig {
            exclude_kinds: vec!["kind:a".into()],
            ..FsmConfig::default()
        },
        FsmConfig {
            exclude_categories: vec!["network".into()],
            ..FsmConfig::default()
        },
        FsmConfig {
            filter_rare: false,
            ..FsmConfig::default()
        },
        FsmConfig {
            drop_exec_failures: false,
            ..FsmConfig::default()
        },
        FsmConfig {
            max_symbol_chars: 64,
            ..FsmConfig::default()
        },
        FsmConfig {
            trace_names: vec!["opencode-vllm".into()],
            ..FsmConfig::default()
        },
        FsmConfig {
            include_active_traces: true,
            ..FsmConfig::default()
        },
        FsmConfig {
            metrics_sample_traces: 10,
            ..FsmConfig::default()
        },
        FsmConfig {
            rebuild_policy: FsmRebuildPolicy::Always,
            ..FsmConfig::default()
        },
    ];
    for variant in variants {
        assert_ne!(config_hash(&variant), baseline);
    }
}
