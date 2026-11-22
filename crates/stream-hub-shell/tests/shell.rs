use std::sync::Mutex;

static ENV_LOCK: Mutex<()> = Mutex::new(());

#[test]
fn smoke_test_creates_os_state_without_network() {
    let _guard = ENV_LOCK.lock().unwrap();
    let temp = tempfile::tempdir().unwrap();
    unsafe { std::env::set_var("STREAM_HUB_DATA_DIR", temp.path()) };
    let result = stream_hub_shell::run_with_args(&["stream-hub".into(), "--smoke-test".into()]);
    unsafe { std::env::remove_var("STREAM_HUB_DATA_DIR") };
    result.unwrap();
    assert!(temp.path().join("stream-hub/config.yaml").exists());
}
