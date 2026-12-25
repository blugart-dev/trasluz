mod common;

use common::mcp::*;
use common::*;
use serde_json::json;

const TAG_STUDY_UID: Tag = (0x0020, 0x000D);
const TAG_BODY_PART: Tag = (0x0018, 0x0015);

fn is_valid_dicom_uid(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 64
        && !value.starts_with('.')
        && !value.ends_with('.')
        && value
            .split('.')
            .all(|part| !part.is_empty() && part.chars().all(|ch| ch.is_ascii_digit()))
}

#[test]
fn listings_hide_free_text_by_default_and_redact_identifiers_when_enabled() {
    let root = TempDir::new("privacy");
    let uid = "1.2.3.9902.1";
    for k in 0..2usize {
        root.write(
            &format!("privacy/cases/DOE_JOHN_case_{k}.dcm"),
            &image_bytes(&privacy_spec(uid, k as f64, k as i32 + 1)),
        );
    }
    root.write("privacy/cases/DOE_JOHN_bad.txt", b"not a dicom file\n");
    let secrets = [
        "DOE",
        "JOHN",
        "PATID-98765",
        "ACC-554433",
        "19881231",
        "Brain Study",
        "T1 Sequence",
    ];

    let mut off = Session::start(root.path());
    off.initialize();
    let listed = off.call_tool(
        "list_series",
        json!({"directory": "privacy", "recursive": true, "detail": true}),
    );
    assert!(listed.get("isError").is_none(), "{listed:?}");
    let raw_off = listed.to_string() + &off.last_raw;
    for secret in secrets {
        assert!(
            !raw_off.contains(secret),
            "default server leaked {secret:?}: {raw_off}"
        );
    }
    let list_json = content_json(&listed);
    assert_eq!(list_json["series"][0]["modality"], json!("MR"));
    assert_eq!(list_json["series"][0]["b_value"], json!(1000.0));
    let studies_off = off.call_tool(
        "list_studies",
        json!({"directory": "privacy", "detail": true}),
    );
    let raw_studies_off = studies_off.to_string() + &off.last_raw;
    for secret in secrets {
        assert!(
            !raw_studies_off.contains(secret),
            "default studies leaked {secret:?}: {raw_studies_off}"
        );
    }
    off.finish();

    let mut on = Session::start_with_args(root.path(), &["--show-free-text"]);
    on.initialize();
    let listed_on = on.call_tool(
        "list_series",
        json!({"directory": "privacy", "recursive": true, "detail": true}),
    );
    let raw_on = listed_on.to_string() + &on.last_raw;
    assert!(
        raw_on.contains("Brain Study") && raw_on.contains("T1 Sequence"),
        "show-free-text should expose real descriptions: {raw_on}"
    );
    assert!(
        !raw_on.contains("[redacted]"),
        "show-free-text must not rewrite text: {raw_on}"
    );
    let studies_on = on.call_tool(
        "list_studies",
        json!({"directory": "privacy", "detail": true}),
    );
    let raw_studies_on = studies_on.to_string() + &on.last_raw;
    assert!(
        !raw_studies_on.contains("[redacted]"),
        "studies show-free-text must not rewrite text: {raw_studies_on}"
    );
    let studies_json = content_json(&studies_on);
    let study_description = studies_json["studies"][0]["description"]
        .as_str()
        .expect("study description with show-free-text");
    assert!(
        study_description.contains("Brain Study"),
        "unexpected real description: {study_description}"
    );
    on.finish();
}

#[test]
fn default_mcp_output_is_allow_listed_and_folder_ids_work_everywhere() {
    let root = TempDir::new("privacy");
    let uid = "1.2.826.0.1.3680043.8.498.777.1";
    let folder = "MUÑOZ Clinic/SUBFOLDER";
    for k in 0..2usize {
        root.write(
            &format!("{folder}/MUÑOZ_secret_file_{k}.dcm"),
            &image_bytes(&privacy_spec_unicode(uid, k as f64, (k + 1) as i32)),
        );
    }
    root.write(
        &format!("{folder}/MUÑOZ_secret_skipped.txt"),
        b"not a dicom file\n",
    );
    let secrets = [
        "MUÑOZ",
        "Clinic",
        "SUBFOLDER",
        "secret_file",
        "secret_skipped",
        "HIDDEN_WARN_VALUE",
        "DOE",
        "JOHN",
        "19881231",
        "ACC-554433",
        "SECRET_STUDY_DESC",
        "SECRET_SERIES_DESC",
    ];
    let mut session = Session::start(root.path());
    session.initialize();
    let listed = session.call_tool(
        "list_series",
        json!({"directory": ".", "recursive": true, "detail": true}),
    );
    assert_ok(&listed, "list_series");
    let raw = listed.to_string() + &session.last_raw;
    for secret in secrets {
        assert!(
            !raw.contains(secret),
            "default response leaked {secret:?}: {raw}"
        );
    }
    assert!(!raw.contains("[redacted]"), "no text rewriting: {raw}");
    let payload = content_json(&listed);
    let directory_id = payload["directory"]
        .as_str()
        .expect("opaque root directory id")
        .to_string();
    assert_ne!(
        directory_id, ".",
        "root must be referred to by an opaque id"
    );
    let series = payload["series"].as_array().expect("series array");
    assert_eq!(series.len(), 1, "{payload}");
    assert_eq!(series[0]["uid"], json!(uid), "UID must not be corrupted");
    assert_eq!(series[0]["modality"], json!("MR"));
    assert_eq!(series[0]["slices"], json!(2));
    assert_eq!(series[0]["body_part"], json!("BRAIN"));
    assert!(series[0].get("description").is_none(), "{payload}");
    assert!(series[0].get("series_description").is_none(), "{payload}");
    assert!(series[0].get("study_description").is_none(), "{payload}");
    let series_dir = series[0]["directory"]
        .as_str()
        .expect("opaque series directory id")
        .to_string();
    assert_ne!(series_dir, folder);
    assert_ne!(series_dir, directory_id);
    let skipped = payload["skipped"].as_array().expect("skipped array");
    assert_eq!(skipped.len(), 1, "{skipped:?}");
    assert!(skipped[0].get("file").is_none(), "{skipped:?}");
    assert!(
        !skipped[0]["reason"].as_str().unwrap_or("").is_empty(),
        "{skipped:?}"
    );

    for (tool, args) in [
        ("list_series", json!({"directory": series_dir})),
        ("list_studies", json!({"directory": series_dir})),
        (
            "render_slice",
            json!({
                "directory": series_dir, "series_uid": uid, "plane": "axial",
                "index": 0, "window": "0,1000"
            }),
        ),
        (
            "render_mip",
            json!({
                "directory": series_dir, "series_uid": uid, "plane": "axial",
                "window": "0,1000"
            }),
        ),
        (
            "probe_voxel",
            json!({"directory": series_dir, "series_uid": uid, "x": 0, "y": 0, "z": 1}),
        ),
        (
            "region_statistics",
            json!({
                "directory": series_dir, "series_uid": uid, "slice": 0,
                "shape": "rectangle", "x": 0, "y": 0, "width": 1, "height": 1
            }),
        ),
        (
            "volume_extrema",
            json!({"directory": series_dir, "series_uid": uid}),
        ),
        (
            "line_profile",
            json!({
                "directory": series_dir, "series_uid": uid,
                "start": {"x": 0, "y": 0, "z": 0},
                "end": {"x": 0, "y": 0, "z": 1}
            }),
        ),
    ] {
        let result = session.call_tool(tool, args);
        assert_ok(&result, tool);
        if tool == "probe_voxel" {
            assert_eq!(content_json(&result)["value"], json!(2.0));
        }
    }
    let explicit = session.call_tool("list_series", json!({"directory": folder, "detail": true}));
    assert_ok(&explicit, "explicit caller path");
    let explicit_raw = explicit.to_string() + &session.last_raw;
    for secret in ["MUÑOZ", "Clinic", "SUBFOLDER"] {
        assert!(
            !explicit_raw.contains(secret),
            "explicit path echoes folder name {secret:?}: {explicit_raw}"
        );
    }
    session.finish();

    let mut again = Session::start(root.path());
    again.initialize();
    let old_id = again.call_tool(
        "list_series",
        json!({"directory": directory_id, "recursive": true}),
    );
    assert_eq!(
        old_id["isError"],
        json!(true),
        "folder ids are salted per server run: {old_id:?}"
    );
    let reopened = again.call_tool("list_series", json!({"directory": ".", "recursive": true}));
    assert_ok(&reopened, "fresh opaque ids in new session");
    let reopened_payload = content_json(&reopened);
    assert_ne!(reopened_payload["directory"], json!(directory_id));
    assert_ne!(
        reopened_payload["series"][0]["directory"],
        json!(series_dir)
    );
    again.finish();

    let mut shown = Session::start_with_args(root.path(), &["--show-free-text"]);
    shown.initialize();
    let raw_list = shown.call_tool(
        "list_series",
        json!({"directory": ".", "recursive": true, "detail": true}),
    );
    assert_ok(&raw_list, "show-free-text list");
    let raw_show = raw_list.to_string() + &shown.last_raw;
    for expected in [
        "MUÑOZ Clinic/SUBFOLDER",
        "MUÑOZ_secret_skipped.txt",
        "SECRET_STUDY_DESC",
        "SECRET_SERIES_DESC",
        "HIDDEN_WARN_VALUE",
    ] {
        assert!(
            raw_show.contains(expected),
            "show-free-text should expose real text/path {expected:?}: {raw_show}"
        );
    }
    assert!(!raw_show.contains("[redacted]"), "no rewriting: {raw_show}");
    let show_json = content_json(&raw_list);
    assert_eq!(show_json["series"][0]["uid"], json!(uid));
    let real_dir = show_json["series"][0]["directory"]
        .as_str()
        .expect("real directory path with flag")
        .to_string();
    assert!(real_dir.contains("MUÑOZ Clinic"));
    let probe = shown.call_tool(
        "probe_voxel",
        json!({"directory": real_dir, "series_uid": uid, "x": 0, "y": 0, "z": 1}),
    );
    assert_ok(&probe, "open with 826 patient id");
    assert_eq!(content_json(&probe)["value"], json!(2.0));
    shown.finish();
}

#[test]
fn invalid_uid_and_modality_are_replaced_by_stable_tool_usable_tokens() {
    let root = TempDir::new("invalid_ids");
    let bad_uid = "SECRET_UID_FREE_TEXT";
    let bad_study = "SECRET_STUDY_UID";
    for k in 0..2usize {
        let mut spec = ImageSpec::new(bad_uid, 2, 2, vec![(k + 1) as i32; 4]);
        spec.modality = "SECRETMODALITY".to_string();
        spec.ipp = [0.0, 0.0, k as f64];
        spec.slice_spacing_hint = Some(1.0);
        spec.extra_elements = vec![explicit_elem(TAG_STUDY_UID, "UI", bad_study.as_bytes())];
        root.write(&format!("case/a{k}.dcm"), &image_bytes(&spec));
    }
    let skip_uid = "SECRET_SKIP_UID";
    let mut good_bad_series = ImageSpec::new(skip_uid, 1, 1, vec![9]);
    good_bad_series.ipp = [0.0, 0.0, 0.0];
    root.write("badseries/good.dcm", &image_bytes(&good_bad_series));
    let mut truncated = image_bytes(&good_bad_series);
    truncated.truncate(truncated.len() - 3);
    root.write("badseries/truncated.dcm", &truncated);

    let mut session = Session::start(root.path());
    session.initialize();
    let listed = session.call_tool(
        "list_series",
        json!({"directory": ".", "recursive": true, "detail": true}),
    );
    assert_ok(&listed, "list_series");
    let raw = listed.to_string() + &session.last_raw;
    for secret in [bad_uid, bad_study, "SECRETMODALITY", skip_uid] {
        assert!(
            !raw.contains(secret),
            "default leaked invalid identifier {secret:?}: {raw}"
        );
    }
    let payload = content_json(&listed);
    let series = payload["series"].as_array().expect("series");
    assert_eq!(series.len(), 1, "{payload}");
    let uid = series[0]["uid"]
        .as_str()
        .expect("replacement uid")
        .to_string();
    let modality = series[0]["modality"]
        .as_str()
        .expect("replacement modality")
        .to_string();
    let study_uid = series[0]["study_uid"]
        .as_str()
        .expect("replacement study uid")
        .to_string();
    assert!(is_valid_dicom_uid(&uid), "replacement UID: {uid}");
    assert!(
        is_valid_dicom_uid(&study_uid),
        "replacement study UID: {study_uid}"
    );
    assert_ne!(uid, bad_uid);
    assert_ne!(study_uid, bad_study);
    assert_ne!(modality, "SECRETMODALITY");
    assert!(
        !modality.is_empty()
            && modality.len() <= 16
            && modality
                .chars()
                .all(|ch| ch.is_ascii_uppercase() || ch.is_ascii_digit()),
        "replacement modality form: {modality:?}"
    );
    let skipped = payload["skipped"].as_array().expect("skipped");
    let skipped_uid = skipped
        .iter()
        .find_map(|entry| entry["uid"].as_str())
        .expect("skipped series uid");
    assert!(
        is_valid_dicom_uid(skipped_uid),
        "skipped UID: {skipped_uid}"
    );
    assert_ne!(skipped_uid, skip_uid);

    let repeat = session.call_tool(
        "list_series",
        json!({"directory": ".", "recursive": true, "detail": true}),
    );
    assert_ok(&repeat, "repeat list");
    let repeat_json = content_json(&repeat);
    assert_eq!(repeat_json["series"][0]["uid"], json!(uid));
    assert_eq!(repeat_json["series"][0]["modality"], json!(modality));
    assert_eq!(repeat_json["series"][0]["study_uid"], json!(study_uid));

    let directory = series[0]["directory"]
        .as_str()
        .expect("series directory id");
    let probe = session.call_tool(
        "probe_voxel",
        json!({"directory": directory, "series_uid": uid, "x": 1, "y": 1, "z": 1}),
    );
    assert_ok(&probe, "probe with replacement uid");
    assert_eq!(content_json(&probe)["value"], json!(2.0));
    let render = session.call_tool(
        "render_slice",
        json!({
            "directory": directory, "series_uid": uid, "plane": "axial",
            "index": 0, "window": "0,10"
        }),
    );
    assert_ok(&render, "render with replacement uid");
    let skipped_select = session.call_tool(
        "probe_voxel",
        json!({"directory": directory, "series_uid": skipped_uid, "x": 0, "y": 0, "z": 0}),
    );
    assert_tool_error_with(&skipped_select, "select skipped replacement uid");
    assert!(!skipped_select.to_string().contains(skip_uid));
    session.finish();

    let mut shown = Session::start_with_args(root.path(), &["--show-free-text"]);
    shown.initialize();
    let shown_list = shown.call_tool("list_series", json!({"directory": ".", "recursive": true}));
    assert_ok(&shown_list, "show-free-text list");
    let shown_raw = shown_list.to_string() + &shown.last_raw;
    assert!(
        shown_raw.contains(bad_uid),
        "flag should expose real UID text: {shown_raw}"
    );
    assert!(
        shown_raw.contains("SECRETMODALITY"),
        "flag should expose real modality text: {shown_raw}"
    );
    shown.finish();
}

#[test]
fn folder_ids_are_salted_per_server_run() {
    let root = TempDir::new("salted_ids");
    let uid = "1.2.3.9955.1";
    simple_series(&root, "guessable_folder", uid, 0.0, 1);
    let mut first = Session::start(root.path());
    first.initialize();
    let first_list = first.call_tool("list_series", json!({"directory": ".", "recursive": true}));
    assert_ok(&first_list, "first list");
    let first_json = content_json(&first_list);
    let first_dir = first_json["series"][0]["directory"]
        .as_str()
        .expect("directory id")
        .to_string();
    let first_root = first_json["directory"]
        .as_str()
        .expect("root id")
        .to_string();
    let repeated = first.call_tool("list_series", json!({"directory": ".", "recursive": true}));
    assert_ok(&repeated, "repeat list");
    let repeated_json = content_json(&repeated);
    assert_eq!(repeated_json["series"][0]["directory"], json!(first_dir));
    assert_eq!(repeated_json["directory"], json!(first_root));
    first.finish();

    let mut second = Session::start(root.path());
    second.initialize();
    let second_list = second.call_tool("list_series", json!({"directory": ".", "recursive": true}));
    assert_ok(&second_list, "second list");
    let second_json = content_json(&second_list);
    let second_dir = second_json["series"][0]["directory"]
        .as_str()
        .expect("second directory id")
        .to_string();
    let second_root = second_json["directory"]
        .as_str()
        .expect("second root id")
        .to_string();
    assert_ne!(first_dir, second_dir, "folder id must be salted per run");
    assert_ne!(first_root, second_root, "root id must be salted per run");
    let old_id = second.call_tool("list_series", json!({"directory": first_dir}));
    assert_tool_error_with(&old_id, "old run folder id");
    let explicit = second.call_tool("list_series", json!({"directory": "guessable_folder"}));
    assert_ok(&explicit, "explicit path still accepted");
    assert_eq!(
        content_json(&explicit)["series"][0]["directory"],
        json!(second_dir)
    );
    second.finish();
}

#[test]
fn standard_body_part_terms_are_allow_listed() {
    let root = TempDir::new("body_parts");
    let terms = [
        "ABDOMEN",
        "ABDOMENPELVIS",
        "ADRENAL",
        "ANKLE",
        "AORTA",
        "ARM",
        "AXILLA",
        "BLADDER",
        "BRAIN",
        "BREAST",
        "CALF",
        "CAROTID",
        "CHEST",
        "CLAVICLE",
        "COCHLEA",
        "COLON",
        "CORNEA",
        "CSPINE",
        "ELBOW",
        "EXTREMITY",
        "EYE",
        "FACE",
        "FEMUR",
        "FINGER",
        "FOOT",
        "FOREARM",
        "GALLBLADDER",
        "HAND",
        "HEAD",
        "HEADNECK",
        "HEART",
        "HIP",
        "ILIAC",
        "JAW",
        "KIDNEY",
        "KNEE",
        "LARYNX",
        "LEG",
        "LIVER",
        "LSPINE",
        "LUNG",
        "MANDIBLE",
        "MASTOID",
        "MAXILLA",
        "NECK",
        "NOSE",
        "ORBIT",
        "OVARY",
        "PANCREAS",
        "PAROTID",
        "PELVIS",
        "PENIS",
        "PITUITARY",
        "PROSTATE",
        "RADIUS",
        "RECTUM",
        "RIB",
        "SACRUM",
        "SCAPULA",
        "SHOULDER",
        "SKULL",
        "SPINE",
        "SPLEEN",
        "STERNUM",
        "THIGH",
        "THORAX",
        "THYROID",
        "TIBIA",
        "TOE",
        "TSPINE",
        "ULNA",
        "URETER",
        "URETHRA",
        "UTERUS",
        "VAGINA",
        "WHOLEBODY",
        "WRIST",
    ];
    for (index, term) in terms.iter().enumerate() {
        let uid = format!("1.2.3.9956.{}", index + 1);
        let mut spec = ImageSpec::new(&uid, 1, 1, vec![1]);
        spec.modality = "MR".to_string();
        spec.extra_elements = vec![explicit_elem(TAG_BODY_PART, "CS", term.as_bytes())];
        root.write(&format!("parts/{index}_{term}.dcm"), &image_bytes(&spec));
    }
    let mut session = Session::start(root.path());
    session.initialize();
    let listed = session.call_tool("list_series", json!({"directory": "parts"}));
    assert_ok(&listed, "list body parts");
    let payload = content_json(&listed);
    let series = payload["series"].as_array().expect("series");
    assert_eq!(series.len(), terms.len(), "{payload}");
    let reported: Vec<&str> = series
        .iter()
        .filter_map(|entry| entry["body_part"].as_str())
        .collect();
    for term in terms {
        assert!(
            reported.contains(&term),
            "missing allow-listed body part {term}: {reported:?}"
        );
    }
    session.finish();
}
