use super::*;
use futures_util::stream;
use tempfile::tempdir;

const FIXTURE: Model = Model {
    algorithm: Algorithm::Noise,
    size: 3,
    sha256: "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
};

#[tokio::test]
async fn interrupted_and_bad_streams_preserve_existing_files() {
    let tmp = tempdir().unwrap();
    let path = tmp.path().join("model.onnx");
    fs::write(&path, b"old").unwrap();
    let cancel = Cancellation::default();
    for chunks in [
        vec![Ok("a"), Err("transfer interrupted")],
        vec![Ok("a")],
        vec![Ok("abc"), Ok("d")],
        vec![Ok("abd")],
    ] {
        let result = FIXTURE
            .store(&path, stream::iter(chunks), &cancel, |_| {})
            .await;
        assert!(result.is_err());
        assert_eq!(fs::read(&path).unwrap(), b"old");
        assert_eq!(fs::read_dir(tmp.path()).unwrap().count(), 1);
    }
    FIXTURE
        .store(
            &path,
            stream::iter([Ok::<_, &str>("a"), Ok("bc")]),
            &cancel,
            |_| {},
        )
        .await
        .unwrap();
    assert_eq!(fs::read(&path).unwrap(), b"abc");
}

#[tokio::test]
async fn dropped_download_removes_staging_file() {
    let tmp = tempdir().unwrap();
    let path = tmp.path().join("model.onnx");
    {
        let cancel = Cancellation::default();
        let future = FIXTURE.store(
            &path,
            stream::pending::<std::result::Result<&str, &str>>(),
            &cancel,
            |_| {},
        );
        tokio::pin!(future);
        assert!(futures_util::poll!(future.as_mut()).is_pending());
        assert_eq!(fs::read_dir(tmp.path()).unwrap().count(), 1);
    }
    assert_eq!(fs::read_dir(tmp.path()).unwrap().count(), 0);
}

#[tokio::test]
async fn verified_cache_skips_network_and_replacement_is_rechecked() {
    let tmp = tempdir().unwrap();
    let path = FIXTURE.path(tmp.path());
    let cancel = Cancellation::default();
    fs::write(&path, b"abc").unwrap();
    assert!(!FIXTURE.download(tmp.path(), &cancel, |_| {}).await.unwrap());
    assert_eq!(FIXTURE.verified_bytes(tmp.path(), &cancel).unwrap(), b"abc");
    fs::write(path, b"abd").unwrap();
    assert!(matches!(
        FIXTURE.verified_bytes(tmp.path(), &cancel),
        Err(Error::Model(_))
    ));
}

#[tokio::test]
async fn cancellation_during_the_final_chunk_prevents_installation() {
    let tmp = tempdir().unwrap();
    let path = tmp.path().join("model.onnx");
    let cancel = Cancellation::default();
    fs::write(&path, b"old").unwrap();
    let transfer = FIXTURE.store(&path, stream::iter([Ok::<_, &str>("abc")]), &cancel, |_| {
        cancel.cancel()
    });
    let result = tokio::select! {
        biased;
        _ = cancel.interrupted() => Err(Error::Interrupted),
        result = transfer => result,
    };
    assert!(matches!(result, Err(Error::Interrupted)));
    assert_eq!(fs::read(path).unwrap(), b"old");
    assert_eq!(fs::read_dir(tmp.path()).unwrap().count(), 1);
}
