mod common;

use common::mcp::*;
use common::*;
use serde_json::{Value, json};

#[test]
fn recursive_listings_report_usable_series_directories() {
    let root = TempDir::new("recursive_dir");
    let uid = "1.2.3.9903.1";
    for k in 0..2usize {
        let mut spec = ImageSpec::new(uid, 2, 2, vec![10 + k as i32; 4]);
        spec.ipp = [0.0, 0.0, k as f64];
        spec.slice_spacing_hint = Some(1.0);
        root.write(&format!("cases/nested/scan_{k}.dcm"), &image_bytes(&spec));
    }
    let mut session = Session::start(root.path());
    session.initialize();
    let listed = session.call_tool("list_series", json!({"directory": ".", "recursive": true}));
    assert!(listed.get("isError").is_none(), "{listed:?}");
    let payload = content_json(&listed);
    let directory = payload["series"][0]["directory"]
        .as_str()
        .expect("recursive list_series must report the series directory")
        .to_string();
    let probe = session.call_tool(
        "probe_voxel",
        json!({
            "directory": directory,
            "series_uid": uid,
            "x": 0,
            "y": 0,
            "z": 1
        }),
    );
    assert!(
        probe.get("isError").is_none(),
        "probe using listed directory failed: {probe:?}"
    );
    assert_eq!(content_json(&probe)["value"], json!(11.0));

    let studies = session.call_tool("list_studies", json!({"directory": "."}));
    let studies_json = content_json(&studies);
    let directory = studies_json["studies"][0]["series"][0]["directory"]
        .as_str()
        .expect("list_studies must report the series directory")
        .to_string();
    let probe = session.call_tool(
        "probe_voxel",
        json!({
            "directory": directory,
            "series_uid": uid,
            "x": 0,
            "y": 0,
            "z": 0
        }),
    );
    assert!(probe.get("isError").is_none(), "probe failed: {probe:?}");
    session.finish();
}

#[test]
fn recursive_listing_entries_match_opening_for_series_split_across_folders() {
    let root = TempDir::new("split_folders");
    let uid = "1.2.3.9942.1";
    for (folder, offset, base) in [("folderA", 0, 1), ("folderB", 4, 101)] {
        for slice in 0..4usize {
            let mut spec = ImageSpec::new(uid, 1, 1, vec![(base + slice) as i32]);
            spec.ipp = [0.0, 0.0, (offset + slice) as f64];
            spec.slice_spacing_hint = Some(1.0);
            root.write(&format!("{folder}/slice_{slice}.dcm"), &image_bytes(&spec));
        }
    }
    let mut session = Session::start(root.path());
    session.initialize();
    let listed = session.call_tool("list_series", json!({"directory": ".", "recursive": true}));
    assert_ok(&listed, "recursive list");
    let raw = listed.to_string() + &session.last_raw;
    for folder in ["folderA", "folderB"] {
        assert!(
            !raw.contains(folder),
            "default leaked folder {folder}: {raw}"
        );
    }
    let payload = content_json(&listed);
    let series = payload["series"].as_array().expect("series");
    assert_eq!(series.len(), 2, "{payload}");
    let mut opened = 0usize;
    for entry in series {
        let slices = entry["slices"].as_u64().expect("slices") as usize;
        let directory = entry["directory"].as_str().expect("directory id");
        let subset = session.call_tool("list_series", json!({"directory": directory}));
        assert_ok(&subset, "open listed directory");
        let subset_json = content_json(&subset);
        let subset_series = subset_json["series"].as_array().expect("subset series");
        assert_eq!(subset_series.len(), 1, "{subset_json}");
        assert_eq!(
            subset_series[0]["slices"].as_u64().unwrap() as usize,
            slices,
            "listing announced {slices} slices but opening the listed directory disagrees: {subset_json}"
        );
        let probe = session.call_tool(
            "probe_voxel",
            json!({"directory": directory, "series_uid": uid, "x": 0, "y": 0, "z": 0}),
        );
        assert_ok(&probe, "probe listed directory");
        opened += 1;
    }
    assert_eq!(opened, 2);
    session.finish();
}

#[test]
fn split_folder_series_opens_with_partial_volume_warning() {
    let root = TempDir::new("split_warning");
    let uid = "1.2.3.9952.1";
    simple_series(&root, "folderA", uid, 0.0, 2);
    simple_series(&root, "folderB", uid, 2.0, 2);
    let mut session = Session::start(root.path());
    session.initialize();
    let listed = session.call_tool("list_series", json!({"directory": ".", "recursive": true}));
    assert_ok(&listed, "recursive list");
    let payload = content_json(&listed);
    let series = payload["series"].as_array().expect("series");
    assert_eq!(series.len(), 2, "{payload}");
    for entry in series {
        let warnings = entry["warnings"].as_array().expect("warnings");
        assert!(
            warnings.iter().any(|warning| {
                let text = warning.as_str().unwrap_or("").to_lowercase();
                text.contains("folder") && (text.contains("split") || text.contains("partial"))
            }),
            "split-folder listing must warn about partial volume: {warnings:?}"
        );
        let directory = entry["directory"].as_str().expect("directory id");
        let flat = session.call_tool("list_series", json!({"directory": directory}));
        assert_ok(&flat, "flat listing of split folder");
        let flat_json = content_json(&flat);
        let flat_warnings = flat_json["series"][0]["warnings"]
            .as_array()
            .expect("flat warnings");
        assert!(
            flat_warnings.iter().any(|w| w
                .as_str()
                .unwrap_or("")
                .to_lowercase()
                .contains("folder")),
            "flat opening must also warn: {flat_warnings:?}"
        );
        let render = session.call_tool(
            "render_slice",
            json!({
                "directory": directory, "series_uid": uid, "plane": "axial",
                "index": 0, "window": "0,10"
            }),
        );
        assert_ok(&render, "render split folder");
        let render_text = render["content"]
            .as_array()
            .unwrap()
            .iter()
            .find(|item| item["type"] == json!("text"))
            .and_then(|item| item["text"].as_str())
            .expect("render text");
        let render_json: Value = serde_json::from_str(render_text).expect("render JSON");
        assert!(
            render_json["warnings"].as_array().unwrap().iter().any(|w| w
                .as_str()
                .unwrap_or("")
                .to_lowercase()
                .contains("folder")),
            "render metadata must warn: {render_json}"
        );
        let probe = session.call_tool(
            "probe_voxel",
            json!({"directory": directory, "series_uid": uid, "x": 0, "y": 0, "z": 0}),
        );
        assert_ok(&probe, "probe split folder");
        let probe_json = content_json(&probe);
        assert!(
            probe_json["warnings"]
                .as_array()
                .is_some_and(|w| w.iter().any(|warning| warning
                    .as_str()
                    .unwrap_or("")
                    .to_lowercase()
                    .contains("folder"))),
            "probe must warn: {probe_json}"
        );
    }
    session.finish();
}

#[test]
fn truncated_file_in_one_folder_does_not_hide_same_series_in_another_folder() {
    let root = TempDir::new("truncated_other_folder");
    let uid = "1.2.3.9953.1";
    simple_series(&root, "good", uid, 0.0, 2);
    let mut spec = ImageSpec::new(uid, 1, 1, vec![7]);
    spec.modality = "MR".to_string();
    spec.ipp = [0.0, 0.0, 2.0];
    root.write("good/extra.dcm", &image_bytes(&spec));
    let mut bad = image_bytes(&spec);
    bad.truncate(bad.len() - 3);
    root.write("truncated/broken.dcm", &bad);

    let mut session = Session::start(root.path());
    session.initialize();
    let listed = session.call_tool(
        "list_series",
        json!({"directory": ".", "recursive": true, "detail": true}),
    );
    assert_ok(&listed, "recursive list");
    let payload = content_json(&listed);
    let series = payload["series"].as_array().expect("series");
    assert_eq!(
        series.len(),
        1,
        "truncated file in another folder must not hide this folder's series: {payload}"
    );
    assert_eq!(series[0]["slices"], json!(3));
    let directory = series[0]["directory"].as_str().expect("directory id");
    let probe = session.call_tool(
        "probe_voxel",
        json!({"directory": directory, "series_uid": uid, "x": 0, "y": 0, "z": 1}),
    );
    assert_ok(&probe, "open listed directory");
    assert_eq!(content_json(&probe)["value"], json!(2.0));
    let flat = session.call_tool("list_series", json!({"directory": directory}));
    assert_ok(&flat, "flat list");
    assert_eq!(
        content_json(&flat)["series"][0]["slices"],
        json!(3),
        "listing and opening must agree"
    );
    session.finish();
}

#[test]
fn cached_folder_id_rechecks_confinement_when_folder_becomes_a_junction() {
    let root = TempDir::new("junction_root");
    let outside = TempDir::new("junction_outside");
    let inside_uid = "1.2.3.9954.1";
    let outside_uid = "1.2.3.9954.2";
    simple_series(&root, "case", inside_uid, 0.0, 1);
    simple_series(&outside, "outside", outside_uid, 0.0, 1);
    let mut session = Session::start(root.path());
    session.initialize();
    let listed = session.call_tool("list_series", json!({"directory": ".", "recursive": true}));
    assert_ok(&listed, "initial list");
    let payload = content_json(&listed);
    let directory = payload["series"][0]["directory"]
        .as_str()
        .expect("folder id")
        .to_string();
    let folder = root.path().join("case");
    let outside_dir = outside.path().join("outside");
    if !replace_with_outside_link(&folder, &outside_dir) {
        session.finish();
        return;
    }
    let listed_after = session.call_tool(
        "list_series",
        json!({"directory": directory, "detail": true}),
    );
    assert_tool_error_with(&listed_after, "list cached id after junction");
    let after_raw = listed_after.to_string();
    assert!(!after_raw.contains(outside_uid));
    let probe = session.call_tool(
        "probe_voxel",
        json!({"directory": directory, "series_uid": outside_uid, "x": 0, "y": 0, "z": 0}),
    );
    assert_tool_error_with(&probe, "probe cached id after junction");
    session.finish();
}
