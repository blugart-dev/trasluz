//! `pet_volume`: what there is inside a ball of a PET, with the numbers of the
//! viewer.

use std::path::Path;

use serde_json::{Map, Value, json};

use crate::doctor::Language;
use crate::viewer::{Asked, MOST_RADIUS, Meter, Rule, Unmeasured};
use crate::volume::{safe_skip_reason, series_uid_appears_in_other_directory};

use super::args::{
    check_allowed_keys, has_non_null, integer_arg, number_arg, parse_common_directory,
    parse_series_uid,
};
use super::presentation::output_warnings;
use super::session::tree_fingerprint;
use super::{McpError, McpServer};

enum Middle {
    Voxel([usize; 3]),
    Point([f64; 3]),
}

pub(super) struct PetArgs {
    directory: String,
    series_uid: String,
    middle: Middle,
    radius: f64,
    rule: Rule,
}

fn parse_middle(args: &Map<String, Value>) -> Result<Middle, McpError> {
    const POINT: &str = "center_mm";
    if !has_non_null(args, &[POINT]) {
        let mut voxel = [0; 3];
        for (side, name) in voxel.iter_mut().zip(["x", "y", "z"]) {
            *side = integer_arg(args, &[name], true)?.unwrap_or_default();
        }
        return Ok(Middle::Voxel(voxel));
    }
    if has_non_null(args, &["x", "y", "z"]) {
        return Err(McpError::invalid_params(
            "specify the middle either with x, y and z or with center_mm, not both",
        ));
    }
    let numbers: Option<Vec<f64>> = args[POINT]
        .as_array()
        .and_then(|numbers| numbers.iter().map(Value::as_f64).collect());
    numbers
        .and_then(|numbers| numbers.try_into().ok())
        .map(Middle::Point)
        .ok_or_else(|| McpError::invalid_params("argument 'center_mm' must be [x, y, z] in mm"))
}

fn parse_rule(args: &Map<String, Value>) -> Result<Rule, McpError> {
    let percent = number_arg(args, &["threshold_percent"], false)?;
    let suv = number_arg(args, &["threshold_suv"], false)?;
    match (percent, suv) {
        (None, None) => Ok(Rule::All),
        (Some(percent), None) => Rule::percent(percent).ok_or_else(|| {
            McpError::invalid_params("argument 'threshold_percent' must be > 0 and at most 100")
        }),
        (None, Some(suv)) => Rule::suv(suv)
            .ok_or_else(|| McpError::invalid_params("argument 'threshold_suv' must be > 0")),
        (Some(_), Some(_)) => Err(McpError::invalid_params(
            "specify either threshold_percent or threshold_suv, not both",
        )),
    }
}

pub(super) fn parse_pet_args(args: &Map<String, Value>) -> Result<PetArgs, McpError> {
    check_allowed_keys(
        args,
        &[
            "directory",
            "dir",
            "path",
            "series_uid",
            "series",
            "x",
            "y",
            "z",
            "center_mm",
            "radius_mm",
            "threshold_percent",
            "threshold_suv",
            "detail",
        ],
    )?;
    let radius = number_arg(args, &["radius_mm"], true)?.unwrap_or_default();
    if !(radius > 0.0 && radius <= MOST_RADIUS) {
        return Err(McpError::invalid_params(format!(
            "argument 'radius_mm' must be > 0 and at most {MOST_RADIUS}"
        )));
    }
    Ok(PetArgs {
        directory: parse_common_directory(args)?,
        series_uid: parse_series_uid(args)?,
        middle: parse_middle(args)?,
        radius,
        rule: parse_rule(args)?,
    })
}

impl McpServer {
    pub(super) fn tool_pet_volume(&mut self, args: &PetArgs) -> Result<String, String> {
        let dir = self.resolve_directory(&args.directory)?;
        let selected = self.selected_series(&dir, &args.series_uid)?;
        let volume = &selected.volume;
        self.bytes_within_limit(volume)?;
        let center = match args.middle {
            Middle::Point(point) => point,
            Middle::Voxel([x, y, z]) => {
                volume.patient_mm(x, y, z).map_err(|err| err.to_string())?
            }
        };
        let asked = Asked {
            center,
            radius: args.radius,
            rule: args.rule,
        };
        let meter = self.meter_of(&dir)?;
        let measured = meter.measure(volume, &asked);
        meter.rest();
        let measured = measured.map_err(|why| {
            // The check looks further in than this tool: there the same slices may
            // have other values, and then it has no block of them.
            let is_told = !matches!(why, Unmeasured::NotFit) || volume.modality != "PT";
            let uid = &volume.series_uid;
            let why = match is_told || !series_uid_appears_in_other_directory(&dir, &dir, uid) {
                true => why,
                false => Unmeasured::OtherSlices,
            };
            why.message(Language::En)
        })?;
        // The check has read them again, or did before.
        let same = selected.check_unchanged();
        same.map_err(|error| safe_skip_reason(&error.to_string()))?;
        let mut payload =
            serde_json::to_value(measured).map_err(|err| format!("serialization failed: {err}"))?;
        payload["warnings"] = json!(output_warnings(&volume.warnings, self.show_free_text));
        serde_json::to_string(&payload).map_err(|err| format!("serialization failed: {err}"))
    }

    /// The folder after its check, which is kept until something in it changes.
    fn meter_of(&mut self, dir: &Path) -> Result<&Meter, String> {
        let failed = |_| "failed to check the folder".to_string();
        let fingerprint = tree_fingerprint(dir).map_err(failed)?;
        let is_same = |(path, seen, _): &(_, u64, _)| path == dir && *seen == fingerprint;
        let kept = self.meter.take().filter(is_same);
        let meter = match kept {
            Some(kept) => kept,
            None => {
                let meter = Meter::open(dir).map_err(|_| failed(String::new()))?;
                (dir.to_path_buf(), fingerprint, meter)
            }
        };
        Ok(&self.meter.insert(meter).2)
    }
}
