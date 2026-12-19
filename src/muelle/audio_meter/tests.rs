// Copyright (c) 2026 Muelle contributors. MIT, see THIRD-PARTY-NOTICES.txt.
// Adapted from crafter-station/Muelle @ 0e9251c61ad026835f8a59d8a04be04d297934ff.
use super::*;
use std::sync::{atomic::AtomicUsize, mpsc};

fn stop(shared: &Shared) {
    shared.change(|control| control.stop = true);
}

#[test]
fn inactive_worker_does_not_open_an_endpoint_and_pause_releases_it() {
    struct Endpoint(Arc<AtomicUsize>);
    impl Drop for Endpoint {
        fn drop(&mut self) {
            self.0.fetch_sub(1, Ordering::Relaxed);
        }
    }
    let watch = Watch {
        shared: Arc::new(Shared::default()),
    };
    let live = Arc::new(AtomicUsize::new(0));
    let opened = Arc::new(AtomicUsize::new(0));
    let reads = Arc::new(AtomicUsize::new(0));
    let (tx, rx) = mpsc::channel();
    let worker = {
        let (shared, live, opened, reads) = (
            watch.shared.clone(),
            live.clone(),
            opened.clone(),
            reads.clone(),
        );
        thread::spawn(move || {
            run(
                &shared,
                || {
                    opened.fetch_add(1, Ordering::Relaxed);
                    live.fetch_add(1, Ordering::Relaxed);
                    let endpoint = Endpoint(live.clone());
                    let reads = reads.clone();
                    Some(move || {
                        let _keep_alive = &endpoint;
                        reads.fetch_add(1, Ordering::Relaxed);
                        Some(0.45)
                    })
                },
                || {
                    tx.send(()).unwrap();
                },
                PERIOD,
            )
        })
    };
    thread::sleep(Duration::from_millis(100));
    assert_eq!(opened.load(Ordering::Relaxed), 0);
    assert!(watch.set_active(true));
    rx.recv_timeout(Duration::from_secs(2)).unwrap();
    assert_eq!(live.load(Ordering::Relaxed), 1);
    // A busy UI receives one outstanding message, rather than flooding the queue.
    thread::sleep(Duration::from_millis(200));
    assert!(rx.try_recv().is_err());
    let levels = watch.levels();
    assert!(levels.iter().any(|&v| v > 0), "active audio should animate");
    assert!(
        levels.iter().all(|&v| v <= 32),
        "levels must remain within 0..=32"
    );
    assert!(reads.load(Ordering::Relaxed) <= 9);
    watch.set_active(false);
    let deadline = Instant::now() + Duration::from_secs(2);
    while live.load(Ordering::Relaxed) != 0 && Instant::now() < deadline {
        thread::yield_now();
    }
    assert_eq!(live.load(Ordering::Relaxed), 0);
    let count = reads.load(Ordering::Relaxed);
    thread::sleep(Duration::from_millis(100));
    assert_eq!(reads.load(Ordering::Relaxed), count);
    assert_eq!(watch.levels(), [0; 4]);
    drop(watch);
    worker.join().unwrap();
}

#[test]
fn failed_endpoint_backs_off_but_device_change_wakes_it_immediately() {
    let watch = Watch {
        shared: Arc::new(Shared::default()),
    };
    let (tx, rx) = mpsc::channel();
    let shared = watch.shared.clone();
    let worker = thread::spawn(move || {
        run::<fn() -> Option<f32>>(
            &shared,
            || {
                tx.send(()).unwrap();
                None
            },
            || panic!("failure must not fabricate activity"),
            PERIOD,
        )
    });
    watch.set_active(true);
    rx.recv_timeout(Duration::from_secs(2)).unwrap();
    assert!(rx.recv_timeout(Duration::from_millis(150)).is_err());
    watch.rebind();
    rx.recv_timeout(Duration::from_millis(500)).unwrap();
    drop(watch);
    worker.join().unwrap();
}

#[test]
fn pause_discards_an_in_flight_read_from_the_previous_generation() {
    let watch = Watch {
        shared: Arc::new(Shared::default()),
    };
    let (started_tx, started_rx) = mpsc::channel();
    let (resume_tx, resume_rx) = mpsc::channel();
    let shared = watch.shared.clone();
    let worker = thread::spawn(move || {
        let mut receiver = Some(resume_rx);
        run(
            &shared,
            || {
                let receiver = receiver.take().unwrap();
                let started = started_tx.clone();
                Some(move || {
                    started.send(()).unwrap();
                    receiver.recv().unwrap();
                    Some(1.0)
                })
            },
            || panic!("stale read must not reach the UI"),
            PERIOD,
        );
    });
    watch.set_active(true);
    started_rx.recv_timeout(Duration::from_secs(2)).unwrap();
    watch.set_active(false);
    resume_tx.send(()).unwrap();
    stop(&watch.shared);
    worker.join().unwrap();
    assert_eq!(watch.levels(), [0; 4]);
}

#[test]
fn meter_silence_and_invalid_values_never_create_activity() {
    let mut dynamics = Dynamics::default();
    for peak in [0.0, -1.0, 0.0005, f32::NAN, f32::INFINITY] {
        assert_eq!(dynamics.step(peak), [0; 4]);
    }
}

#[test]
fn sustained_moderate_loudness_stays_dynamic_instead_of_pinning_at_max() {
    let mut dynamics = Dynamics::default();
    let mut last = [0; 4];
    for _ in 0..40 {
        last = dynamics.step(0.65);
    }
    // Bars should be visibly active without all four pinning at the 32 ceiling.
    assert!(
        last.iter().any(|&v| v > 4),
        "bars should be active: {last:?}"
    );
    assert!(
        last.iter().any(|&v| v < 28),
        "bars should not all pin at ceiling: {last:?}"
    );
    let min = *last.iter().min().unwrap();
    let max = *last.iter().max().unwrap();
    assert!(
        max > min,
        "bars should vary across the 4 positions: {last:?}"
    );
}

#[test]
fn quiet_audio_stays_lower_than_loud_beats_and_decays_to_zero_on_silence() {
    let mut quiet = Dynamics::default();
    let mut loud = Dynamics::default();
    for _ in 0..12 {
        quiet.step(0.10);
        loud.step(0.85);
    }
    let quiet_sum: u16 = quiet.step(0.10).into_iter().map(u16::from).sum();
    let loud_sum: u16 = loud.step(0.85).into_iter().map(u16::from).sum();
    assert!(
        quiet_sum < loud_sum,
        "quiet ({quiet_sum}) should stay noticeably lower than loud ({loud_sum})"
    );

    // Silence must smoothly decay back to [0; 4].
    let mut decayed = [32; 4];
    for _ in 0..35 {
        decayed = loud.step(0.0);
    }
    assert_eq!(decayed, [0; 4]);
}
