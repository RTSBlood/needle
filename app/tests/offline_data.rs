//! Drives the offline data screens the way a user would, against the simulator's fictional data
//! set: no network is involved. One test only, because the user interface belongs to one thread.

#![cfg(not(target_os = "android"))]

use std::path::Path;
use std::rc::Rc;
use std::thread;
use std::time::Duration;

use i_slint_backend_testing::{TestingBackend, TestingBackendOptions};
use needle::controller::Controller;
use needle::platform::Platform;
use needle::simulator::{self, SimulatedPlatform};
use needle::{AppWindow, AreaState, Choice, Data, DataActivity, DataConfirm, DataProblem, Prefs};
use needle_core::locale::LANGUAGES;
use slint::{ComponentHandle, Model};

/// Runs the event loop for a while, so that the reports of the worker thread arrive.
fn pump(duration: Duration) {
    thread::spawn(move || {
        thread::sleep(duration);
        slint::quit_event_loop().unwrap();
    });
    slint::run_event_loop().unwrap();
}

/// Lets the running operation end.
fn wait(data: &Data<'_>) {
    for _ in 0..600 {
        pump(Duration::from_millis(25));
        if data.get_activity() == DataActivity::Idle {
            return;
        }
    }
    panic!("the operation never ended");
}

fn files(blocks: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(blocks)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

#[test]
fn areas_are_listed_downloaded_shared_and_deleted() {
    slint::platform::set_platform(Box::new(TestingBackend::new(TestingBackendOptions {
        mock_time: true,
        threading: true,
        renderer_name: None,
    })))
    .unwrap();
    let scratch = std::env::temp_dir().join(format!("needle-app-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&scratch);
    let blocks = scratch.join("data").join("blocks");

    let window = AppWindow::new().unwrap();
    let platform: Rc<dyn Platform> = Rc::new(SimulatedPlatform::new());
    let settings = simulator::settings();
    assert!(!settings.offline_streets);
    let controller = Controller::with_settings(&window, &platform, settings, Some(scratch.clone()));
    let data = window.global::<Data>();
    let prefs = window.global::<Prefs>();

    // Nothing is fetched until the user asks.
    assert!(data.get_can_download());
    assert_eq!(data.get_dataset(), "");
    assert_eq!(data.get_rows().row_count(), 0);
    assert_eq!(data.get_used(), 0.0);

    data.invoke_refresh();
    assert_eq!(data.get_activity(), DataActivity::List);
    wait(&data);
    assert_eq!(data.get_problem(), DataProblem::None);
    assert_eq!(data.get_dataset(), "2026-01-01");
    assert_eq!(data.get_rows().row_count(), 1);

    // Browsing down, and back up.
    data.invoke_open("demo".into());
    assert_eq!(
        (data.get_depth(), data.get_trail().as_str()),
        (1, "Demoland")
    );
    let names: Vec<String> = data.get_rows().iter().map(|row| row.name.into()).collect();
    assert_eq!(names, ["Coastland", "Hillmark"]);
    data.invoke_open("demo/coast".into());
    assert_eq!(data.get_trail(), "Demoland › Coastland");
    data.invoke_up();
    assert_eq!(data.get_depth(), 1);

    // A download is confirmed first, with its size.
    data.invoke_download("demo/coast/harbour".into());
    assert_eq!(data.get_confirm(), DataConfirm::Download);
    assert_eq!(data.get_confirm_name(), "Harbour County");
    let one_block = data.get_confirm_size();
    assert!(one_block > 0.0);
    assert!(files(&blocks).is_empty());
    data.invoke_accept();
    assert_eq!(data.get_activity(), DataActivity::Download);
    wait(&data);
    assert_eq!(data.get_problem(), DataProblem::None);
    assert_eq!(files(&blocks).len(), 1);
    assert_eq!(data.get_installed().row_count(), 1);
    assert!(data.get_used() > 0.0);
    // Downloading an area turns the feature on.
    assert!(prefs.get_offline_streets());

    // The second county shares a block with the first: only the other one is fetched.
    data.invoke_download("demo/coast/quarry".into());
    let second = data.get_confirm_size();
    data.invoke_accept();
    wait(&data);
    assert_eq!(files(&blocks).len(), 2);
    assert!(second > 0.0 && second < data.get_used());
    let coast = data.get_rows().iter().find(|row| row.id == "demo/coast");
    assert_eq!(coast.unwrap().state, AreaState::Complete);

    // Deleting the first county frees nothing: the other still needs the shared block.
    data.invoke_remove("demo/coast/harbour".into());
    assert_eq!(data.get_confirm(), DataConfirm::Remove);
    assert_eq!(data.get_confirm_size(), 0.0);
    data.invoke_accept();
    assert_eq!(data.get_installed().row_count(), 1);
    assert_eq!(files(&blocks).len(), 2);

    // The speed-limit module fetches what the downloaded areas lack, once confirmed.
    data.invoke_set_limits(true);
    assert!(data.get_limits());
    assert_eq!(data.get_confirm(), DataConfirm::Update);
    data.invoke_accept();
    wait(&data);
    assert_eq!(files(&blocks).len(), 4);
    assert!(data.get_update_size() < 0.0);
    // Turning it off deletes its files, once confirmed.
    data.invoke_set_limits(false);
    assert_eq!(data.get_confirm(), DataConfirm::LimitsOff);
    assert!(data.get_limits());
    data.invoke_accept();
    assert!(!data.get_limits());
    assert_eq!(files(&blocks).len(), 2);

    // A search looks through every level and tells where each result is.
    data.invoke_search("hill".into());
    assert!(data.get_searching());
    let found: Vec<_> = data.get_rows().iter().collect();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].location, "Demoland");
    assert_eq!(found[0].state, AreaState::Partial);
    data.invoke_search("".into());

    // A cancelled download keeps what arrived and reports no failure.
    data.invoke_download("demo/hills".into());
    data.invoke_accept();
    data.invoke_cancel();
    assert_eq!(data.get_activity(), DataActivity::Stopping);
    wait(&data);
    assert_eq!(data.get_problem(), DataProblem::None);
    assert_eq!(data.get_installed().row_count(), 1);

    // A larger area brings the smaller ones: the county downloaded before is part of it now.
    let mine = |data: &Data<'_>| -> Vec<String> {
        let rows = data.get_installed();
        rows.iter().map(|row| row.name.into()).collect()
    };
    data.invoke_download("demo".into());
    data.invoke_accept();
    wait(&data);
    assert_eq!(files(&blocks).len(), 3);
    assert_eq!(mine(&data), ["Demoland"]);
    let countries: Vec<_> = data.get_rows().iter().collect();
    assert_eq!(countries.len(), 2);
    assert!(countries.iter().all(|row| row.installed));
    data.invoke_open("demo/coast".into());
    assert!(data.get_rows().iter().all(|row| row.installed));
    data.invoke_up();

    // One of its countries is deleted on its own: only the block nothing else needs goes, and
    // the other country stays on the device, listed in place of the whole.
    data.invoke_remove("demo/hills".into());
    assert_eq!(data.get_confirm(), DataConfirm::Remove);
    assert_eq!(data.get_confirm_name(), "Hillmark");
    assert!(data.get_confirm_size() > 0.0 && data.get_confirm_size() < data.get_used());
    data.invoke_accept();
    assert_eq!(data.get_problem(), DataProblem::None);
    assert_eq!(files(&blocks).len(), 2);
    assert_eq!(mine(&data), ["Coastland"]);
    let countries: Vec<_> = data.get_rows().iter().collect();
    assert_eq!(
        (countries[0].name.as_str(), countries[0].installed),
        ("Coastland", true)
    );
    assert_eq!(countries[0].state, AreaState::Complete);
    assert_eq!(
        (countries[1].name.as_str(), countries[1].installed),
        ("Hillmark", false)
    );
    assert_eq!(countries[1].state, AreaState::Partial);
    // What is not on the device cannot be deleted.
    data.invoke_remove("demo/hills".into());
    assert_eq!(data.get_confirm(), DataConfirm::None);

    // The same one level down. The county that stays needs every block of the one that goes:
    // nothing is freed, and it is listed in place of its country.
    data.invoke_remove("demo/coast/harbour".into());
    assert_eq!(data.get_confirm_size(), 0.0);
    data.invoke_accept();
    assert_eq!(files(&blocks).len(), 2);
    assert_eq!(mine(&data), ["Quarry County"]);

    // The lists follow the alphabet of the language of the app. In French an accent leaves a
    // name in its place; in Turkish "ç" is a letter of its own, between "c" and "d".
    let choose = |tag: &str| {
        let position = LANGUAGES.iter().position(|language| language.tag == tag);
        // Position 0 follows the device.
        prefs.invoke_set_choice(
            Choice::Language,
            i32::try_from(position.unwrap()).unwrap() + 1,
        );
    };
    let shown = |data: &Data<'_>| -> Vec<String> {
        let rows = data.get_rows();
        rows.iter().map(|row| row.name.into()).collect()
    };
    data.invoke_download("demo/hills".into());
    data.invoke_accept();
    wait(&data);
    assert_eq!(shown(&data), ["Coastland", "Hillmark"]);
    assert_eq!(mine(&data), ["Hillmark", "Quarry County"]);
    choose("fr");
    assert_eq!(shown(&data), ["Éperon", "Littoral"]);
    assert_eq!(mine(&data), ["Éperon", "Grandes Carrières"]);
    choose("tr");
    assert_eq!(shown(&data), ["Çakıllı Kıyı", "Dağ Ülkesi"]);
    assert_eq!(mine(&data), ["Dağ Ülkesi", "Taş Ocağı"]);
    choose("en");
    assert_eq!(shown(&data), ["Coastland", "Hillmark"]);

    data.invoke_remove_all();
    assert_eq!(data.get_confirm(), DataConfirm::RemoveAll);
    data.invoke_accept();
    assert_eq!(data.get_installed().row_count(), 0);
    assert_eq!(data.get_used(), 0.0);
    assert!(files(&blocks).is_empty());

    controller.shutdown();
    drop(controller);
    std::fs::remove_dir_all(&scratch).unwrap();
}
