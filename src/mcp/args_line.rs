use serde_json::{Map, Value};

use super::McpError;
use super::args::{
    check_allowed_keys, integer_arg, number_arg, parse_common_directory, parse_series_uid,
};
use super::args_render::parse_detail_arg;

#[derive(Clone, Copy)]
pub(super) enum PointSpec {
    Voxel([f64; 3]),
    PatientMm([f64; 3]),
}

pub(super) struct LineProfileArgs {
    pub(super) directory: String,
    pub(super) series_uid: String,
    pub(super) start: PointSpec,
    pub(super) end: PointSpec,
    pub(super) step_mm: Option<f64>,
    pub(super) samples: Option<usize>,
}

pub(super) fn parse_triple(value: &Value, what: &str) -> Result<[f64; 3], McpError> {
    let parse_number = |value: &Value| -> Result<f64, McpError> {
        value
            .as_f64()
            .filter(|number| number.is_finite())
            .ok_or_else(|| {
                McpError::invalid_params(format!("{what} components must be finite numbers"))
            })
    };
    match value {
        Value::Array(items) if items.len() == 3 => Ok([
            parse_number(&items[0])?,
            parse_number(&items[1])?,
            parse_number(&items[2])?,
        ]),
        Value::Object(object) => {
            let x = object
                .get("x")
                .ok_or_else(|| McpError::invalid_params(format!("{what} requires x, y, z")))?;
            let y = object
                .get("y")
                .ok_or_else(|| McpError::invalid_params(format!("{what} requires x, y, z")))?;
            let z = object
                .get("z")
                .ok_or_else(|| McpError::invalid_params(format!("{what} requires x, y, z")))?;
            Ok([parse_number(x)?, parse_number(y)?, parse_number(z)?])
        }
        Value::String(text) => {
            let parts: Vec<&str> = text.split(',').map(str::trim).collect();
            if parts.len() != 3 {
                return Err(McpError::invalid_params(format!(
                    "{what} string must be 'x,y,z'"
                )));
            }
            let parse = |part: &str| -> Result<f64, McpError> {
                part.parse::<f64>()
                    .ok()
                    .filter(|number| number.is_finite())
                    .ok_or_else(|| {
                        McpError::invalid_params(format!("invalid {what} value '{part}'"))
                    })
            };
            Ok([parse(parts[0])?, parse(parts[1])?, parse(parts[2])?])
        }
        _ => Err(McpError::invalid_params(format!(
            "{what} must be [x,y,z], an {{x,y,z}} object, or 'x,y,z'"
        ))),
    }
}

pub(super) fn parse_point_spec(value: &Value, name: &str) -> Result<PointSpec, McpError> {
    if let Value::Object(object) = value {
        if let Some(mm) = object
            .get("patient_mm")
            .or_else(|| object.get("mm"))
            .filter(|value| !value.is_null())
        {
            return Ok(PointSpec::PatientMm(parse_triple(mm, name)?));
        }
        if let Some(voxel) = object.get("voxel") {
            return match voxel {
                Value::Object(inner) => Ok(PointSpec::Voxel(parse_triple(
                    &Value::Object(inner.clone()),
                    name,
                )?)),
                _ => Ok(PointSpec::Voxel(parse_triple(voxel, name)?)),
            };
        }
    }
    Ok(PointSpec::Voxel(parse_triple(value, name)?))
}

pub(super) fn parse_line_point(
    args: &Map<String, Value>,
    primary_keys: &[&str],
    voxel_keys: &[&str],
    mm_keys: &[&str],
) -> Result<Option<PointSpec>, McpError> {
    for key in primary_keys {
        if let Some(value) = args.get(*key).filter(|value| !value.is_null()) {
            return Ok(Some(parse_point_spec(value, key)?));
        }
    }
    for key in mm_keys {
        if let Some(value) = args.get(*key).filter(|value| !value.is_null()) {
            return Ok(Some(PointSpec::PatientMm(parse_triple(value, key)?)));
        }
    }
    for key in voxel_keys {
        if let Some(value) = args.get(*key).filter(|value| !value.is_null()) {
            return Ok(Some(PointSpec::Voxel(parse_triple(value, key)?)));
        }
    }
    Ok(None)
}

pub(super) fn parse_line_profile_args(
    args: &Map<String, Value>,
) -> Result<LineProfileArgs, McpError> {
    check_allowed_keys(
        args,
        &[
            "directory",
            "dir",
            "path",
            "series_uid",
            "series",
            "detail",
            "compact",
            "start",
            "end",
            "from",
            "to",
            "start_voxel",
            "end_voxel",
            "start_mm",
            "end_mm",
            "start_patient_mm",
            "end_patient_mm",
            "x0",
            "y0",
            "z0",
            "x1",
            "y1",
            "z1",
            "step_mm",
            "step",
            "samples",
        ],
    )?;
    let directory = parse_common_directory(args)?;
    let series_uid = parse_series_uid(args)?;
    // It is accepted, as in the other tools, and there is nothing more to say.
    parse_detail_arg(args)?;
    let has_flat = ["x0", "y0", "z0", "x1", "y1", "z1"]
        .iter()
        .any(|key| args.get(*key).is_some_and(|value| !value.is_null()));
    let (start, end) = if has_flat {
        let get = |key: &str| -> Result<f64, McpError> {
            number_arg(args, &[key], true)?.ok_or_else(|| {
                McpError::invalid_params(format!("missing required argument '{key}'"))
            })
        };
        (
            PointSpec::Voxel([get("x0")?, get("y0")?, get("z0")?]),
            PointSpec::Voxel([get("x1")?, get("y1")?, get("z1")?]),
        )
    } else {
        let start = parse_line_point(
            args,
            &["start", "from"],
            &["start_voxel"],
            &["start_mm", "start_patient_mm"],
        )?
        .ok_or_else(|| {
            McpError::invalid_params(
                "missing line profile point 'start' (voxel x,y,z or patient_mm)",
            )
        })?;
        let end = parse_line_point(
            args,
            &["end", "to"],
            &["end_voxel"],
            &["end_mm", "end_patient_mm"],
        )?
        .ok_or_else(|| {
            McpError::invalid_params("missing line profile point 'end' (voxel x,y,z or patient_mm)")
        })?;
        (start, end)
    };
    let step_mm = match number_arg(args, &["step_mm", "step"], false)? {
        Some(value) if value > 0.0 => Some(value),
        Some(_) => {
            return Err(McpError::invalid_params("argument 'step_mm' must be > 0"));
        }
        None => None,
    };
    let samples = match integer_arg(args, &["samples"], false)? {
        Some(value) if (2..=100_000).contains(&value) => Some(value),
        Some(_) => {
            return Err(McpError::invalid_params(
                "argument 'samples' must be between 2 and 100000",
            ));
        }
        None => None,
    };
    if step_mm.is_some() && samples.is_some() {
        return Err(McpError::invalid_params(
            "specify either step_mm or samples, not both",
        ));
    }
    Ok(LineProfileArgs {
        directory,
        series_uid,
        start,
        end,
        step_mm,
        samples,
    })
}
