use super::*;

#[test]
fn cli_errors_are_nonzero_with_stderr() {
    let dir = TempDir::new("cli_errors");
    dir.write("a.dcm", &image_bytes(&mip_volume()));
    dir.write("b.dcm", &image_bytes(&mip_volume_second()));
    let d = dir_arg(dir.path());
    let uid = "1.2.3.10";
    let good_out = path_arg(&dir.path().join("out.png"));
    let no_parent_out = path_arg(&dir.path().join("missing_parent").join("out.png"));

    let missing_dir = path_arg(&dir.path().join("no_such_directory"));

    let cases: Vec<(&str, Vec<String>)> = vec![
        ("no args", vec![]),
        ("unknown command", vec![s("bogus")]),
        ("series missing dir", vec![s("series")]),
        (
            "series nonexistent dir",
            vec![s("series"), missing_dir.clone()],
        ),
        ("series extra arg", vec![s("series"), d.clone(), s("extra")]),
        (
            "slice missing option",
            vec![s("slice"), d.clone(), s("--series"), s(uid)],
        ),
        (
            "slice unknown option",
            vec![
                s("slice"),
                d.clone(),
                s("--series"),
                s(uid),
                s("--plane"),
                s("axial"),
                s("--index"),
                s("0"),
                s("--window"),
                s("100,100"),
                s("--out"),
                good_out.clone(),
                s("--bogus"),
                s("x"),
            ],
        ),
        (
            "duplicate option",
            vec![
                s("slice"),
                d.clone(),
                s("--series"),
                s(uid),
                s("--series"),
                s(uid),
                s("--plane"),
                s("axial"),
                s("--index"),
                s("0"),
                s("--window"),
                s("100,100"),
                s("--out"),
                good_out.clone(),
            ],
        ),
        (
            "missing option value",
            vec![
                s("slice"),
                d.clone(),
                s("--series"),
                s(uid),
                s("--plane"),
                s("axial"),
                s("--index"),
                s("0"),
                s("--window"),
                s("100,100"),
                s("--out"),
            ],
        ),
        (
            "bad plane",
            vec![
                s("slice"),
                d.clone(),
                s("--series"),
                s(uid),
                s("--plane"),
                s("axial2"),
                s("--index"),
                s("0"),
                s("--window"),
                s("100,100"),
                s("--out"),
                good_out.clone(),
            ],
        ),
        (
            "bad index",
            vec![
                s("slice"),
                d.clone(),
                s("--series"),
                s(uid),
                s("--plane"),
                s("axial"),
                s("--index"),
                s("abc"),
                s("--window"),
                s("100,100"),
                s("--out"),
                good_out.clone(),
            ],
        ),
        (
            "negative index",
            vec![
                s("slice"),
                d.clone(),
                s("--series"),
                s(uid),
                s("--plane"),
                s("axial"),
                s("--index"),
                s("-1"),
                s("--window"),
                s("100,100"),
                s("--out"),
                good_out.clone(),
            ],
        ),
        (
            "out of range index",
            vec![
                s("slice"),
                d.clone(),
                s("--series"),
                s(uid),
                s("--plane"),
                s("axial"),
                s("--index"),
                s("9"),
                s("--window"),
                s("100,100"),
                s("--out"),
                good_out.clone(),
            ],
        ),
        (
            "bad window",
            vec![
                s("slice"),
                d.clone(),
                s("--series"),
                s(uid),
                s("--plane"),
                s("axial"),
                s("--index"),
                s("0"),
                s("--window"),
                s("0,0"),
                s("--out"),
                good_out.clone(),
            ],
        ),
        (
            "unknown series",
            vec![
                s("probe"),
                d.clone(),
                s("--series"),
                s("9.9.9"),
                s("--voxel"),
                s("0,0,0"),
            ],
        ),
        (
            "bad voxel arity",
            vec![
                s("probe"),
                d.clone(),
                s("--series"),
                s(uid),
                s("--voxel"),
                s("1,2"),
            ],
        ),
        (
            "bad voxel negative",
            vec![
                s("probe"),
                d.clone(),
                s("--series"),
                s(uid),
                s("--voxel"),
                s("-1,0,0"),
            ],
        ),
        (
            "voxel out of range",
            vec![
                s("probe"),
                d.clone(),
                s("--series"),
                s(uid),
                s("--voxel"),
                s("99,0,0"),
            ],
        ),
        (
            "unwritable output",
            vec![
                s("mip"),
                d.clone(),
                s("--series"),
                s(uid),
                s("--plane"),
                s("axial"),
                s("--window"),
                s("100,100"),
                s("--out"),
                no_parent_out.clone(),
            ],
        ),
        (
            "mip bad plane",
            vec![
                s("mip"),
                d.clone(),
                s("--series"),
                s(uid),
                s("--plane"),
                s("diagonal"),
                s("--window"),
                s("100,100"),
                s("--out"),
                good_out.clone(),
            ],
        ),
    ];

    for (label, args) in &cases {
        assert_error(label, args);
    }
}

#[test]
fn cli_fails_when_selected_series_file_cannot_be_read() {
    let dir = TempDir::new("cli_unreadable_member");
    let uid = "1.2.3.950.1";
    for (name, value, z) in [("s_0.dcm", 10, 0.0), ("s_1.dcm", 20, 1.0)] {
        let mut slice = spec(uid, "CT", 1, 1, vec![value], [1.0, 1.0], [0.0, 0.0, z]);
        slice.slice_spacing_hint = Some(1.0);
        dir.write(name, &image_bytes(&slice));
    }
    let locked_path = dir.path().join("s_1.dcm");
    #[cfg(windows)]
    let _lock = {
        use std::os::windows::fs::OpenOptionsExt;
        std::fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(&locked_path)
            .expect("lock slice exclusively")
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&locked_path, std::fs::Permissions::from_mode(0o000))
            .expect("make slice unreadable");
    }
    assert!(
        std::fs::read(&locked_path).is_err(),
        "test precondition: locked file must not be readable"
    );

    let mip_out = dir.path().join("mip.png");
    let output = trasluz(&[
        s("mip"),
        dir_arg(dir.path()),
        s("--series"),
        s(uid),
        s("--plane"),
        s("axial"),
        s("--window"),
        s("127.5,255"),
        s("--out"),
        path_arg(&mip_out),
    ]);
    assert!(
        !output.status.success(),
        "mip must fail when a selected-series file cannot be read; stdout={:?}",
        String::from_utf8_lossy(&output.stdout)
    );
    assert!(output.stdout.is_empty());
    let stderr = String::from_utf8_lossy(&output.stderr).to_lowercase();
    assert!(
        stderr.contains("unreadable")
            || stderr.contains("cannot read")
            || stderr.contains("s_1.dcm")
            || stderr.contains("i/o"),
        "unhelpful mip stderr: {stderr}"
    );
    assert!(!mip_out.exists(), "failed mip must not write PNG");

    let output = trasluz(&[
        s("probe"),
        dir_arg(dir.path()),
        s("--series"),
        s(uid),
        s("--voxel"),
        s("0,0,1"),
    ]);
    assert!(
        !output.status.success(),
        "probe must not silently report fewer slices; stdout={:?}",
        String::from_utf8_lossy(&output.stdout)
    );
    assert!(output.stdout.is_empty());
    assert!(!output.stderr.is_empty());
}

#[test]
fn the_program_says_its_name() {
    for args in [["--version"], ["-V"]] {
        let output = trasluz(&args.map(s));
        assert!(output.status.success());
        assert_eq!(
            String::from_utf8_lossy(&output.stdout),
            concat!("trasluz ", env!("CARGO_PKG_VERSION"), "\n")
        );
    }
    let output = trasluz(&[s("--help")]);
    let help = String::from_utf8_lossy(&output.stdout).into_owned();
    assert!(help.starts_with("Trasluz: "), "{help}");
    assert!(!help.replace("--voxel", "").contains("voxel"), "{help}");
}

#[test]
fn cli_applies_total_volume_memory_budget() {
    let dir = TempDir::new("cli_total_budget");
    let uid = "1.2.3.7001.5";
    let rows = 256usize;
    let cols = 256usize;
    for slice in 0..9usize {
        let mut spec = ImageSpec::new(
            uid,
            rows as u16,
            cols as u16,
            vec![(slice % 200) as i32; rows * cols],
        );
        spec.ipp = [0.0, 0.0, slice as f64];
        spec.slice_spacing_hint = Some(1.0);
        dir.write(&format!("slice_{slice}.dcm"), &image_bytes(&spec));
    }
    let out = dir.path().join("mip.png");
    let output = trasluz_with_env(
        &[
            "mip".to_string(),
            dir_arg(dir.path()),
            "--series".to_string(),
            uid.to_string(),
            "--plane".to_string(),
            "axial".to_string(),
            "--window".to_string(),
            "127.5,255".to_string(),
            "--out".to_string(),
            dir_arg(&out),
        ],
        "TRASLUZ_DECODE_MEMORY_MB",
        "1",
    );
    assert!(
        !output.status.success(),
        "CLI must reject a multi-file volume exceeding the total memory budget"
    );
    let stderr = String::from_utf8_lossy(&output.stderr).to_lowercase();
    assert!(
        stderr.contains("memory") && (stderr.contains("budget") || stderr.contains("limit")),
        "budget error message: {stderr}"
    );
    assert!(
        !out.exists(),
        "failed CLI command must not create an output PNG"
    );
}
