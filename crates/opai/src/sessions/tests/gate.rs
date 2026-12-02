//! Reserving a model for a delete: refused while it is in use, its idle sessions released first, and every request for
//! it held until the reservation ends.

use super::*;

/// Every artifact of Kyoto is named with this; none of Tokyo's is.
const KYOTO: &str = "up_kyoto_";

/// A request for `id` on the CPU that builds a fresh fake numbered from `builds`.
async fn request(cache: &SessionCache<Fake>, builds: &AtomicUsize, id: &ArtifactId) -> SessionHandle<Fake> {
    build_through(cache, builds, id, ExecutionProvider::Cpu).await.unwrap()
}

/// Whether `task` is still waiting after the runtime has had every chance to run it.
async fn still_waiting<T>(task: &tokio::task::JoinHandle<T>) -> bool {
    for _ in 0..50 {
        tokio::task::yield_now().await;
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
    !task.is_finished()
}

#[tokio::test]
async fn a_model_a_run_holds_a_session_of_is_refused() {
    let (cache, builds) = counting_cache();
    let handle = request(&cache, &builds, &kyoto()).await;

    assert!(matches!(cache.reserve(KYOTO), Err(InUse)));
    assert_eq!(cache.resident(), 1, "a refused reservation released the session anyway");

    drop(handle);
    assert!(cache.reserve(KYOTO).is_ok(), "released by its run, the model is still refused");
}

#[tokio::test]
async fn a_model_being_built_is_refused() {
    let cache: Arc<SessionCache<Fake>> = Arc::new(SessionCache::default());
    let (finish, finished) = tokio::sync::oneshot::channel::<()>();

    let building = tokio::spawn({
        let cache = Arc::clone(&cache);
        async move {
            cache
                .get_or_build(
                    &kyoto(),
                    ExecutionProvider::Cpu,
                    ExecutionProvider::Cpu,
                    &Interest::default(),
                    |_| async {
                        finished.await.unwrap();
                        Ok(Some(Fake(1)))
                    },
                )
                .await
        }
    });
    assert!(still_waiting(&building).await, "the build finished before it could be raced");

    assert!(matches!(cache.reserve(KYOTO), Err(InUse)), "a model being installed or built was reserved");

    finish.send(()).unwrap();
    drop(building.await.unwrap().unwrap());
    assert!(cache.reserve(KYOTO).is_ok());
}

#[tokio::test]
async fn an_idle_session_is_released_and_freed_before_the_reservation_returns() {
    let cache: SessionCache<Dropping> = SessionCache::default();
    let released = Arc::new(Mutex::new(Vec::new()));
    build_and_release(&cache, &released, &kyoto(), 1).await;
    build_and_release(&cache, &released, &tokyo(), 2).await;

    let (log, reservation) = logging::records_of_blocking("info", || cache.reserve(KYOTO));
    let reservation = reservation.expect("an idle model was refused");

    assert_eq!(*lock(&released), vec![1], "the idle session was not freed inside the reservation");
    assert_eq!(cache.resident(), 1, "another model's session went too");
    let record = records(&log, "released resident sessions");
    assert_eq!(record.len(), 1, "{log}");
    assert_eq!(field(record[0], "reason"), Some("deleting"));
    assert_eq!(field(record[0], "artifacts"), Some(kyoto().as_str()));
    drop(reservation);
}

#[tokio::test]
async fn a_request_during_a_reservation_waits_and_then_builds_afresh() {
    let (cache, builds) = counting_cache();
    drop(request(&cache, &builds, &kyoto()).await);

    let reservation = cache.reserve(KYOTO).unwrap();
    let waiting = tokio::spawn({
        let cache = Arc::clone(&cache);
        let builds = Arc::clone(&builds);
        async move { request(&cache, &builds, &kyoto()).await }
    });

    assert!(still_waiting(&waiting).await, "a request for a model being deleted was served");
    assert_eq!(builds.load(Ordering::SeqCst), 1, "a request built during the reservation");

    drop(reservation);
    let handle = waiting.await.unwrap();

    assert_eq!(*handle.session(), Fake(2), "the request was not served a fresh build");
}

#[tokio::test]
async fn a_reservation_ended_by_a_panic_still_wakes_its_waiters() {
    let (cache, builds) = counting_cache();

    let waiting = {
        let reservation = cache.reserve(KYOTO).unwrap();
        let waiting = tokio::spawn({
            let cache = Arc::clone(&cache);
            let builds = Arc::clone(&builds);
            async move { request(&cache, &builds, &kyoto()).await }
        });
        assert!(still_waiting(&waiting).await);

        // The delete failing part of the way through, as a panic unwinding past the guard.
        let unwound = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
            let _held = reservation;
            panic!("the delete failed");
        }));
        assert!(unwound.is_err());
        waiting
    };

    let handle = tokio::time::timeout(Duration::from_secs(5), waiting).await.expect("the waiter was never woken");
    assert_eq!(*handle.unwrap().session(), Fake(1));
}

#[tokio::test]
async fn a_reservation_of_one_model_does_not_hold_up_another() {
    let (cache, builds) = counting_cache();
    let _reservation = cache.reserve(KYOTO).unwrap();

    let other = tokio::time::timeout(Duration::from_secs(5), request(&cache, &builds, &tokyo())).await;

    assert!(other.is_ok(), "a request for Tokyo waited on Kyoto's delete");
}

#[tokio::test]
async fn a_request_for_an_artifact_not_on_disk_waits_too() {
    // Any artifact of the model, not only the ones that were found on disk: a request for Kyoto at another scale
    // during the delete would otherwise install beside folders being removed.
    let (cache, builds) = counting_cache();
    let reservation = cache.reserve(KYOTO).unwrap();
    let other_scale = crate::models::test_support::artifacts(
        crate::models::UpscaleVariant::Kyoto(crate::models::FloatPrecision::Fp16),
        2.0,
    )
    .remove(0);
    assert!(other_scale.as_str().starts_with(KYOTO) && other_scale != kyoto());

    let waiting = tokio::spawn({
        let cache = Arc::clone(&cache);
        let builds = Arc::clone(&builds);
        async move { request(&cache, &builds, &other_scale).await }
    });

    assert!(still_waiting(&waiting).await, "another of the model's artifacts was served during its delete");
    drop(reservation);
    waiting.await.unwrap();
}
