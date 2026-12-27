use super::*;

#[test]
fn mcp_confines_paths_rejects_links_caches_volumes_and_writes_nothing() {
    let root = TempDir::new("mcp_root");
    let outside = TempDir::new("mcp_outside");
    let uid = "1.2.3.933.1";
    write_series(
        &root,
        "cache/a",
        uid,
        "CT",
        2,
        2,
        2,
        [1.0, 1.0],
        1.0,
        |x, y, k| (k * 10 + y * 2 + x) as i32,
    );
    let outside_uid = "1.2.3.933.2";
    write_series(
        &outside,
        "outside/a",
        outside_uid,
        "CT",
        1,
        1,
        1,
        [1.0, 1.0],
        1.0,
        |_, _, _| 7,
    );

    let mut session = Session::start(root.path());
    session.initialize();

    // Traversal and absolute paths are refused.
    let outside_name = outside
        .path()
        .file_name()
        .unwrap()
        .to_str()
        .unwrap()
        .to_string();
    let traversal_dir = format!("../{outside_name}");
    for directory in [
        traversal_dir.clone(),
        outside.path().to_string_lossy().into_owned(),
        "cache/../cache".to_string(),
        "C:\\Windows".to_string(),
        "/etc".to_string(),
    ] {
        let result = session.call_tool("list_series", json!({"directory": directory}));
        assert_tool_error(&result);
    }
    let traversal_render = session.call_tool(
        "render_slice",
        json!({
            "directory": traversal_dir,
            "series_uid": outside_uid,
            "plane": "axial",
            "index": 0
        }),
    );
    assert_tool_error(&traversal_render);

    // Symlink/junction traversal is refused when the OS lets the test make one.
    let link_path = root.path().join("link_outside");
    let link_made = {
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(outside.path(), &link_path).is_ok()
        }
        #[cfg(windows)]
        {
            std::os::windows::fs::symlink_dir(outside.path(), &link_path).is_ok()
        }
    };
    if link_made {
        let result = session.call_tool("list_series", json!({"directory": "link_outside"}));
        assert_tool_error(&result);
        let result = session.call_tool(
            "render_slice",
            json!({
                "directory": "link_outside",
                "series_uid": outside_uid,
                "plane": "axial",
                "index": 0
            }),
        );
        assert_tool_error(&result);
    }
    let root_before: Vec<_> = std::fs::read_dir(root.path())
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();

    // First call loads the whole volume into the cache.
    let first_probe = session.call_tool(
        "probe_voxel",
        json!({
            "directory": "cache",
            "series_uid": uid,
            "x": 1,
            "y": 0,
            "z": 1
        }),
    );
    assert!(
        first_probe.get("isError").is_none(),
        "probe error: {first_probe:?}"
    );
    let first_value = content_json(&first_probe)["value"].clone();
    assert_eq!(first_value, json!(11.0));
    let render_before = session.call_tool(
        "render_mip",
        json!({
            "directory": "cache",
            "series_uid": uid,
            "plane": "sagittal",
            "window": "127.5,255"
        }),
    );
    assert!(render_before.get("isError").is_none());

    // Removing a source slice must be noticed; cached results must not go stale.
    std::fs::remove_file(root.path().join("cache/a_1.dcm")).expect("remove cached source slice");
    let cached_probe = session.call_tool(
        "probe_voxel",
        json!({
            "directory": "cache",
            "series_uid": uid,
            "x": 1,
            "y": 0,
            "z": 1
        }),
    );
    assert_eq!(
        cached_probe.get("isError"),
        Some(&json!(true)),
        "stale cache served probe after slice removal: {cached_probe:?}"
    );
    let render_after = session.call_tool(
        "render_mip",
        json!({
            "directory": "cache",
            "series_uid": uid,
            "plane": "sagittal",
            "window": "127.5,255"
        }),
    );
    assert!(
        render_after.get("isError").is_none(),
        "cache render error: {render_after:?}"
    );
    assert_ne!(
        content_png(&render_after).1,
        content_png(&render_before).1,
        "stale cache served old MIP after slice removal"
    );

    // No files created beside the DICOM inputs.
    let root_after: Vec<_> = std::fs::read_dir(root.path())
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    assert_eq!(root_before, root_after);

    // Patient identity fields are absent from every result and error.
    let phi_root = TempDir::new("mcp_phi");
    let phi_uid = "1.2.3.934.1";
    for k in 0..2 {
        let mut spec = explicit_spec(
            phi_uid,
            2,
            2,
            vec![10 + k, 20 + k, 30 + k, 40 + k],
            [1.0, 1.0],
            [0.0, 0.0, k as f64],
        );
        spec.extra_elements = vec![
            explicit_elem((0x0010, 0x0010), "PN", b"DOE^JOHN"),
            explicit_elem((0x0010, 0x0020), "LO", b"PATIENT-SECRET-123"),
            explicit_elem((0x0010, 0x0030), "DA", b"19700101"),
        ];
        phi_root.write(&format!("phi/{k}.dcm"), &image_bytes(&spec));
    }
    session.finish();
    let mut phi_session = Session::start(phi_root.path());
    phi_session.initialize();
    let checks = [
        phi_session.call_tool("list_series", json!({"directory": "phi"})),
        phi_session.call_tool(
            "render_slice",
            json!({
                "directory": "phi", "series_uid": phi_uid,
                "plane": "axial", "index": 0, "window": "127.5,255"
            }),
        ),
        phi_session.call_tool(
            "render_mip",
            json!({
                "directory": "phi", "series_uid": phi_uid,
                "plane": "axial", "window": "127.5,255"
            }),
        ),
        phi_session.call_tool(
            "probe_voxel",
            json!({"directory": "phi", "series_uid": phi_uid, "x": 0, "y": 0, "z": 0}),
        ),
        phi_session.call_tool(
            "region_statistics",
            json!({
                "directory": "phi", "series_uid": phi_uid, "slice": 0,
                "shape": "rectangle", "x": 0, "y": 0, "width": 2, "height": 2
            }),
        ),
        phi_session.call_tool(
            "render_slice",
            json!({
                "directory": "phi", "series_uid": phi_uid,
                "plane": "axial", "index": 99
            }),
        ),
    ];
    for (index, result) in checks.iter().enumerate() {
        let serialized = serde_json::to_string(result).unwrap();
        for secret in ["DOE^JOHN", "PATIENT-SECRET-123", "19700101"] {
            assert!(
                !serialized.contains(secret),
                "check {index} leaked {secret}: {serialized}"
            );
        }
    }
    phi_session.finish();
}

#[test]
fn mcp_cache_revalidates_folder_changes_and_enforces_memory_budgets() {
    let root = TempDir::new("mcp_cache_budget");
    let reval_uid = "1.2.3.962.1";
    write_series(
        &root,
        "reval/a",
        reval_uid,
        "CT",
        2,
        2,
        2,
        [1.0, 1.0],
        1.0,
        |x, y, k| (k * 10 + y * 2 + x) as i32,
    );
    let v1_uid = "1.2.3.962.2";
    write_series(
        &root,
        "v1/a",
        v1_uid,
        "CT",
        384,
        384,
        1,
        [1.0, 1.0],
        1.0,
        |x, y, _| ((x + y) % 251) as i32,
    );
    let v2_uid = "1.2.3.962.3";
    write_series(
        &root,
        "v2/a",
        v2_uid,
        "CT",
        384,
        384,
        1,
        [1.0, 1.0],
        1.0,
        |x, y, _| ((x * 3 + y) % 251) as i32,
    );
    let vbig_uid = "1.2.3.962.4";
    write_series(
        &root,
        "vbig/a",
        vbig_uid,
        "CT",
        384,
        384,
        2,
        [1.0, 1.0],
        1.0,
        |x, y, k| ((x + y + k) % 251) as i32,
    );

    let mut session = Session::start(root.path());
    session.initialize();
    let first = session.call_tool(
        "probe_voxel",
        json!({
            "directory": "reval",
            "series_uid": reval_uid,
            "x": 1, "y": 0, "z": 1
        }),
    );
    assert_eq!(content_json(&first)["value"], json!(11.0));

    // Modify a source slice in place; cache must revalidate and see the new value.
    let mut changed = explicit_spec(
        reval_uid,
        2,
        2,
        vec![100, 101, 102, 111],
        [1.0, 1.0],
        [0.0, 0.0, 1.0],
    );
    changed.slice_spacing_hint = Some(1.0);
    changed.extra_elements = vec![explicit_elem((0x0008, 0x1030), "LO", b"changed")];
    std::fs::write(root.path().join("reval/a_1.dcm"), image_bytes(&changed))
        .expect("overwrite source slice");
    let updated = session.call_tool(
        "probe_voxel",
        json!({
            "directory": "reval",
            "series_uid": reval_uid,
            "x": 1, "y": 0, "z": 1
        }),
    );
    assert!(
        updated.get("isError").is_none(),
        "updated probe error: {updated:?}"
    );
    assert_eq!(content_json(&updated)["value"], json!(101.0));

    // Remove the slice; stale cache must not continue answering.
    std::fs::remove_file(root.path().join("reval/a_1.dcm")).expect("remove slice");
    let after_remove = session.call_tool(
        "probe_voxel",
        json!({
            "directory": "reval",
            "series_uid": reval_uid,
            "x": 1, "y": 0, "z": 1
        }),
    );
    assert_tool_error(&after_remove);
    session.finish();

    // Per-volume budget: 384x384x2 raw samples = 1.125 MiB > 1 MiB.
    let mut volume_limited = Session::start_with_args(
        root.path(),
        &["--max-volume-mb", "1", "--max-cache-mb", "8"],
    );
    volume_limited.initialize();
    let too_big = volume_limited.call_tool(
        "probe_voxel",
        json!({
            "directory": "vbig",
            "series_uid": vbig_uid,
            "x": 0, "y": 0, "z": 0
        }),
    );
    assert_tool_error(&too_big);
    let message = content_text(&too_big).to_lowercase();
    assert!(
        message.contains("volume")
            && (message.contains("budget") || message.contains("limit"))
            && message.contains("memory"),
        "per-volume budget message: {message}"
    );
    volume_limited.finish();

    // Cache budget: each 384x384x1 volume is 0.5625 MiB; a new volume must
    // evict the least recently used cached volume instead of failing.
    let mut cache_limited = Session::start_with_args(
        root.path(),
        &["--max-volume-mb", "2", "--max-cache-mb", "1"],
    );
    cache_limited.initialize();
    let one = cache_limited.call_tool(
        "probe_voxel",
        json!({
            "directory": "v1",
            "series_uid": v1_uid,
            "x": 0, "y": 0, "z": 0
        }),
    );
    assert!(one.get("isError").is_none(), "first volume failed: {one:?}");
    let two = cache_limited.call_tool(
        "probe_voxel",
        json!({
            "directory": "v2",
            "series_uid": v2_uid,
            "x": 0, "y": 0, "z": 0
        }),
    );
    assert!(
        two.get("isError").is_none(),
        "second volume should evict first instead of failing: {two:?}"
    );
    let still_one = cache_limited.call_tool(
        "probe_voxel",
        json!({
            "directory": "v1",
            "series_uid": v1_uid,
            "x": 0, "y": 0, "z": 0
        }),
    );
    assert!(still_one.get("isError").is_none());
    cache_limited.finish();
}

#[test]
fn mcp_cache_evicts_least_recently_used_volume() {
    let root = TempDir::new("mcp_lru");
    let mut uids = Vec::new();
    for (name, dir_name) in [("A", "a"), ("B", "b"), ("C", "c")] {
        let uid = format!("1.2.3.7001.lru.{name}");
        write_series(
            &root,
            &format!("{dir_name}/volume"),
            &uid,
            "CT",
            320,
            320,
            1,
            [1.0, 1.0],
            1.0,
            |x, y, _| ((x + y) % 101) as i32,
        );
        uids.push(uid);
    }
    let mut session = Session::start_with_args(
        root.path(),
        &["--max-volume-mb", "1", "--max-cache-mb", "1"],
    );
    session.initialize();
    let probe = |session: &mut Session, dir_name: &str, uid: &str| {
        session.call_tool(
            "probe_voxel",
            json!({
                "directory": dir_name,
                "series_uid": uid,
                "x": 0, "y": 0, "z": 0
            }),
        )
    };
    // A and B both fit (2 * 0.39 MiB < 1 MiB).
    for (dir_name, uid) in [("a", &uids[0]), ("b", &uids[1])] {
        let response = probe(&mut session, dir_name, uid);
        assert!(
            response.get("isError").is_none(),
            "{dir_name}: {response:?}"
        );
    }
    // Touch A so B is least recently used.
    let response = probe(&mut session, "a", &uids[0]);
    assert!(response.get("isError").is_none(), "touch A: {response:?}");
    // Loading C must evict B, not fail.
    let response = probe(&mut session, "c", &uids[2]);
    assert!(response.get("isError").is_none(), "load C: {response:?}");
    // A was the most recently used and must still load cleanly too.
    let response = probe(&mut session, "a", &uids[0]);
    assert!(
        response.get("isError").is_none(),
        "A after LRU: {response:?}"
    );
    session.finish();
}
