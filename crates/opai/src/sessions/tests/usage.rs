//! Every successful acquisition records when its artifact was used, and nothing about recording it can fail the run.

use super::*;
use crate::storage::usage::USAGE_FILE;

/// Waits for the detached write of a use to land: the run hands it to a blocking thread and does not wait for it.
async fn until_recorded(usage: &Usage, id: &ArtifactId) -> Option<std::time::SystemTime> {
    for _ in 0..2_000 {
        if usage.writes() > 0 {
            return usage.last_used(|artifact| artifact == id.as_str());
        }
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
    None
}

/// Gives a detached write that should not happen every chance to.
async fn settle() {
    for _ in 0..50 {
        tokio::task::yield_now().await;
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
}

#[tokio::test]
async fn a_successful_acquisition_records_its_artifact() {
    let server = HfServer::start();
    let (_root, app_dir) = app();
    let bench = Arc::new(Bench::default());
    let id = kyoto();
    let sessions = sessions(&bench, &server, models_for(&[&id]), &app_dir, machine_supporting(false, false, false));

    sessions
        .session(&id, &Tuning::default(), ExecutionProvider::Cpu, &Interest::default())
        .await
        .unwrap();

    assert!(until_recorded(sessions.usage(), &id).await.is_some(), "the acquisition was not recorded");
    assert!(app_dir.join(USAGE_FILE).is_file(), "the record was not written to disk");
}

#[tokio::test]
async fn a_resident_hit_within_the_hour_does_not_write_again() {
    let server = HfServer::start();
    let (_root, app_dir) = app();
    let bench = Arc::new(Bench::default());
    let id = kyoto();
    let sessions = sessions(&bench, &server, models_for(&[&id]), &app_dir, machine_supporting(false, false, false));

    drop(
        sessions
            .session(&id, &Tuning::default(), ExecutionProvider::Cpu, &Interest::default())
            .await
            .unwrap(),
    );
    until_recorded(sessions.usage(), &id).await.expect("the first acquisition was not recorded");

    for _ in 0..10 {
        drop(
            sessions
                .session(&id, &Tuning::default(), ExecutionProvider::Cpu, &Interest::default())
                .await
                .unwrap(),
        );
    }
    settle().await;

    assert_eq!(bench.builds(), 1, "the later acquisitions were not resident hits");
    assert_eq!(sessions.usage().writes(), 1, "uses within the hour wrote the record again");
}

#[tokio::test]
async fn a_failed_acquisition_records_nothing() {
    let server = HfServer::start();
    let (_root, app_dir) = app();
    let bench = Arc::new(Bench { unreadable: true, ..Bench::default() });
    let id = kyoto();
    let sessions = sessions(&bench, &server, models_for(&[&id]), &app_dir, machine_supporting(false, false, false));

    sessions
        .session(&id, &Tuning::default(), ExecutionProvider::Cpu, &Interest::default())
        .await
        .unwrap_err();
    settle().await;

    assert_eq!(sessions.usage().writes(), 0);
    assert_eq!(sessions.usage().last_used(|_| true), None);
}

#[tokio::test]
async fn a_stopped_acquisition_records_nothing() {
    let server = HfServer::start();
    let (_root, app_dir) = app();
    let bench = Arc::new(Bench::default());
    let id = kyoto();
    let sessions = sessions(&bench, &server, models_for(&[&id]), &app_dir, machine_supporting(false, false, false));
    server.stall_model(&format!("{id}.onnx"), 32 * 1024);

    // Stopped before it starts: the request withdraws as soon as it joins, and the transfer stops for want of anyone
    // waiting on it.
    let cancel = CancellationToken::new();
    cancel.cancel();
    let interest = Interest { on_progress: None, cancel };

    let outcome = sessions.session(&id, &Tuning::default(), ExecutionProvider::Cpu, &interest).await;
    settle().await;

    let Err(SessionError::Install(error)) = &outcome else {
        panic!("a request cancelled before its transfer returned {outcome:?}");
    };
    assert!(matches!(**error, InitError::Stopped), "the stop was reported as {error}");
    assert_eq!(sessions.usage().writes(), 0);
    assert_eq!(sessions.usage().last_used(|_| true), None);
}

#[tokio::test]
async fn a_record_that_cannot_be_written_still_hands_out_the_session() {
    let server = HfServer::start();
    let (_root, app_dir) = app();
    let bench = Arc::new(Bench::default());
    let id = kyoto();
    let sessions = sessions(&bench, &server, models_for(&[&id]), &app_dir, machine_supporting(false, false, false));
    // A folder where the record's file goes: reading it and renaming over it both fail.
    std::fs::create_dir_all(app_dir.join(USAGE_FILE)).unwrap();

    let handle = sessions.session(&id, &Tuning::default(), ExecutionProvider::Cpu, &Interest::default()).await;
    settle().await;

    assert!(handle.is_ok(), "the run failed because its use could not be recorded: {handle:?}");
    assert_eq!(sessions.usage().writes(), 0);
    assert!(app_dir.join(USAGE_FILE).is_dir());
}
