use std::ffi::OsStr;
use std::path::Path;
use std::process::{Command, Output};

use serde_json::Value;

pub fn voxel(args: &[String]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_voxel"))
        .args(args)
        .output()
        .expect("spawn voxel binary")
}

pub fn voxel_with_env(args: &[String], key: &str, value: &str) -> Output {
    Command::new(env!("CARGO_BIN_EXE_voxel"))
        .args(args)
        .env(key, value)
        .output()
        .expect("spawn voxel binary")
}

pub fn voxel_os(args: &[&OsStr]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_voxel"))
        .args(args)
        .output()
        .expect("spawn voxel binary")
}

pub fn out_arg(path: &Path) -> &OsStr {
    path.as_os_str()
}

pub fn dir_arg(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

pub fn series_json(dir: &Path) -> Value {
    let output = voxel(&["series".to_string(), dir_arg(dir)]);
    assert!(
        output.status.success(),
        "series failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).expect("series JSON")
}
