use serde_json::{Map, Value, json};

use crate::i18n::Language;
use crate::render::{CropRect, Plane, RenderMetadata, RenderedImage};
use crate::volume::{Volume, tells_of_a_mixture};

use super::windows::window_json;
use super::{
    DOCTOR_TOOL, LINE_PROFILE_TOOL, LIST_SERIES_TOOL, LIST_STUDIES_TOOL, MAX_IMAGE_SIZE,
    PROBE_VOXEL_TOOL, REGION_STATISTICS_TOOL, RENDER_MIP_TOOL, RENDER_SLICE_TOOL,
    VOLUME_EXTREMA_TOOL, WindowInfo,
};

pub(super) fn voxel_axis_name(axis: usize) -> &'static str {
    match axis {
        0 => "x",
        1 => "y",
        _ => "z",
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn render_metadata_json(
    plane: Plane,
    index: Option<usize>,
    image: &RenderedImage,
    metadata: &RenderMetadata,
    window_info: &WindowInfo,
    warnings: &[String],
    detail: bool,
    crop: Option<CropRect>,
    zoom: Option<f64>,
) -> Value {
    let edge_json = |edge: crate::render::EdgeDirection| json!({"direction": edge.direction, "code": edge.code});
    let edges = metadata.screen_edges;
    let mapping = &metadata.image_mapping;
    let size = json!({"width": image.width, "height": image.height});
    let mut mapping_json = Map::new();
    mapping_json.insert("width".to_string(), json!(image.width));
    mapping_json.insert("height".to_string(), json!(image.height));
    mapping_json.insert("mm_per_pixel".to_string(), json!(metadata.mm_per_pixel));
    mapping_json.insert(
        "column_axis".to_string(),
        json!(voxel_axis_name(mapping.column_axis)),
    );
    mapping_json.insert(
        "row_axis".to_string(),
        json!(voxel_axis_name(mapping.row_axis)),
    );
    mapping_json.insert(
        "normal_axis".to_string(),
        json!(voxel_axis_name(mapping.normal_axis)),
    );
    mapping_json.insert(
        "column_direction".to_string(),
        json!(mapping.column_direction),
    );
    mapping_json.insert("row_direction".to_string(), json!(mapping.row_direction));
    mapping_json.insert(
        "normal_projection".to_string(),
        json!(mapping.normal_projection),
    );
    mapping_json.insert(
        "fixed_normal_voxel_index".to_string(),
        json!(mapping.fixed_normal_voxel_index),
    );
    mapping_json.insert(
        "voxel_affine_exact".to_string(),
        json!(mapping.voxel_affine_exact),
    );
    mapping_json.insert("origin_voxel".to_string(), json!(mapping.origin_voxel));
    mapping_json.insert(
        "column_step_voxel".to_string(),
        json!(mapping.column_step_voxel),
    );
    mapping_json.insert("row_step_voxel".to_string(), json!(mapping.row_step_voxel));
    mapping_json.insert("origin_axis_mm".to_string(), json!(mapping.origin_axis_mm));
    mapping_json.insert("column_step_mm".to_string(), json!(mapping.column_step_mm));
    mapping_json.insert("row_step_mm".to_string(), json!(mapping.row_step_mm));
    mapping_json.insert(
        "origin_patient_mm".to_string(),
        json!(mapping.origin_patient_mm),
    );
    mapping_json.insert(
        "column_step_patient_mm".to_string(),
        json!(mapping.column_step_patient_mm),
    );
    mapping_json.insert(
        "row_step_patient_mm".to_string(),
        json!(mapping.row_step_patient_mm),
    );
    mapping_json.insert(
        "pixel_axis_spacing_mm".to_string(),
        json!({
            "x": mapping.pixel_axis_spacing_mm[0],
            "y": mapping.pixel_axis_spacing_mm[1]
        }),
    );
    if detail {
        mapping_json.insert(
            "pixel_center_convention".to_string(),
            json!("integer (col,row) coordinates are pixel centers; col increases left-to-right, row increases top-to-bottom"),
        );
        mapping_json.insert(
            "slice_positions_mm".to_string(),
            json!(mapping.slice_positions_mm),
        );
        mapping_json.insert(
            "voxel_formula".to_string(),
            json!("voxel = origin_voxel + col * column_step_voxel + row * row_step_voxel (when voxel_affine_exact is true; for non-uniform slice positions use origin_axis_mm + col*column_step_mm + row*row_step_mm and slice_positions_mm)"),
        );
        mapping_json.insert(
            "patient_formula".to_string(),
            json!("patient_mm = origin_patient_mm + col * column_step_patient_mm + row * row_step_patient_mm"),
        );
    }
    if let Some(tilt) = mapping.gantry_tilt_deg {
        mapping_json.insert("gantry_tilt_deg".to_string(), json!(tilt));
        mapping_json.insert(
            "shear_slope_mm_per_mm".to_string(),
            json!(mapping.shear_slope_mm_per_mm.unwrap_or([0.0, 0.0])),
        );
        mapping_json.insert(
            "shear_corrected".to_string(),
            json!(mapping.shear_corrected),
        );
        mapping_json.insert("background_outside_data".to_string(), json!(true));
        if detail || mapping.shear_corrected {
            mapping_json.insert(
                "slice_drift_mm".to_string(),
                json!(mapping.slice_drift_mm.as_deref().unwrap_or(&[])),
            );
        }
        if detail {
            mapping_json.insert(
                "slice_origins_mm".to_string(),
                json!(mapping.slice_origins_mm.as_deref().unwrap_or(&[])),
            );
        }
        if mapping.shear_corrected {
            let formula = "virtual_mm = origin_axis_mm + col * column_step_mm + row * row_step_mm; locate the native slice index k (and interpolation weight) from virtual_mm along the slice axis (volume K) using slice_positions_mm; for each bracketing slice k, acquired_i = (virtual_mm[I] - slice_drift_mm[k][0]) / pixel_axis_spacing_mm.x and acquired_j = (virtual_mm[J] - slice_drift_mm[k][1]) / pixel_axis_spacing_mm.y, then blend acquired samples by the slice weight";
            mapping_json.insert("voxel_formula".to_string(), json!(formula));
            mapping_json.insert("shear_fallback_formula".to_string(), json!(formula));
        }
    }
    let mut metadata_json = json!({
        "plane": plane.as_str(),
        "index": index,
        "width": image.width,
        "height": image.height,
        "size": size,
        "mm_per_pixel": metadata.mm_per_pixel,
        "window": window_json(window_info),
        "screen_edges": {
            "left": edge_json(edges.left),
            "right": edge_json(edges.right),
            "top": edge_json(edges.top),
            "bottom": edge_json(edges.bottom)
        },
        "warnings": warnings,
        "image_mapping": Value::Object(mapping_json)
    });
    if detail {
        metadata_json["screen_edge_codes"] = json!({
            "left": edges.left.code,
            "right": edges.right.code,
            "top": edges.top.code,
            "bottom": edges.bottom.code
        });
        metadata_json["patient_directions"] = json!({
            "left": edges.left.direction,
            "right": edges.right.direction,
            "top": edges.top.direction,
            "bottom": edges.bottom.direction
        });
    }
    if let Some(tilt) = mapping.gantry_tilt_deg {
        metadata_json["gantry_tilt_deg"] = json!(tilt);
        metadata_json["shear_corrected"] = json!(mapping.shear_corrected);
    }
    if let Some(crop) = crop {
        metadata_json["crop"] = json!({
            "x": crop.x,
            "y": crop.y,
            "width": crop.width,
            "height": crop.height
        });
    }
    if let Some(zoom) = zoom
        && (zoom - 1.0).abs() > 1e-12
    {
        metadata_json["zoom"] = json!(zoom);
    }
    metadata_json
}

pub(super) fn tools_list() -> Value {
    let directory_schema = json!({
        "type": "string",
        "description": "Directory relative to the server root (default '.'). Absolute paths, '..' components, and symbolic links/reparse points are rejected."
    });
    let window_properties = json!({
        "window": {
            "type": "string",
            "description": "Preset name (lung, soft-tissue, bone, brain) or explicit 'C,W' window."
        },
        "window_preset": {
            "type": "string",
            "enum": ["lung", "soft-tissue", "bone", "brain"],
            "description": "Named window preset (alternative to 'window')."
        },
        "window_center": {
            "type": "number",
            "description": "Explicit window center (requires window_width)."
        },
        "window_width": {
            "type": "number",
            "description": "Explicit window width > 0 (requires window_center)."
        }
    });
    let max_size_schema = json!({
        "type": "integer",
        "minimum": 1,
        "maximum": MAX_IMAGE_SIZE,
        "description": "Maximum returned image side in pixels (default 768 or server --max-size)."
    });
    let detail_schema = json!({
        "type": ["boolean", "string"],
        "description": "Compact by default; true/'full' includes verbose mapping arrays, slice positions, formulas, warnings and skipped entries."
    });
    let crop_schema = json!({
        "description": "Optional crop rectangle in pixels of the uncropped rendered image: {x,y,width,height}, {x,y,x1,y1}, [x,y,width,height], or 'x,y,width,height'."
    });
    let zoom_schema = json!({
        "type": "number",
        "exclusiveMinimum": 0,
        "description": "Optional magnification factor applied to the cropped region (default 1)."
    });
    let mut render_slice_props = Map::new();
    render_slice_props.insert("directory".to_string(), directory_schema.clone());
    render_slice_props.insert(
        "series_uid".to_string(),
        json!({"type": "string", "description": "SeriesInstanceUID to load."}),
    );
    render_slice_props.insert(
        "plane".to_string(),
        json!({"type": "string", "enum": ["axial", "coronal", "sagittal"]}),
    );
    render_slice_props.insert(
        "index".to_string(),
        json!({"type": "integer", "minimum": 0}),
    );
    if let Value::Object(window_map) = window_properties.clone() {
        for (key, value) in window_map {
            render_slice_props.insert(key, value);
        }
    }
    render_slice_props.insert("max_size".to_string(), max_size_schema.clone());
    render_slice_props.insert("detail".to_string(), detail_schema.clone());
    render_slice_props.insert("crop".to_string(), crop_schema.clone());
    render_slice_props.insert("zoom".to_string(), zoom_schema.clone());
    let mut render_mip_props = render_slice_props.clone();
    render_mip_props.remove("index");
    let pagination_props = json!({
        "detail": detail_schema,
        "recursive": {"type": "boolean", "description": "Traverse subdirectories recursively."},
        "limit": {"type": "integer", "minimum": 1, "maximum": 10000},
        "offset": {"type": "integer", "minimum": 0},
        "page": {"type": "integer", "minimum": 1},
        "page_size": {"type": "integer", "minimum": 1, "maximum": 10000}
    });
    let mut list_props = Map::new();
    list_props.insert("directory".to_string(), directory_schema.clone());
    if let Value::Object(map) = pagination_props {
        for (key, value) in map {
            list_props.insert(key, value);
        }
    }
    json!([
        {
            "name": LIST_SERIES_TOOL,
            "title": "List DICOM series",
            "description": "List usable series in a directory relative to the server root (compact by default; pass detail=true for skipped entries and verbose fields). Supplying recursive=true traverses subdirectories. Metadata only; never decodes pixel data.",
            "inputSchema": {
                "type": "object",
                "properties": Value::Object(list_props.clone())
            },
            "annotations": {
                "readOnlyHint": true,
                "destructiveHint": false,
                "idempotentHint": true,
                "openWorldHint": false
            }
        },
        {
            "name": LIST_STUDIES_TOOL,
            "title": "Discover studies and series recursively",
            "description": "Recursively discover studies and series under a directory with study/series descriptions and body part, date-free and without patient identifiers. Paginated by study and compact by default (detail=true adds warnings/skipped entries).",
            "inputSchema": {
                "type": "object",
                "properties": Value::Object(list_props.clone())
            },
            "annotations": {
                "readOnlyHint": true,
                "destructiveHint": false,
                "idempotentHint": true,
                "openWorldHint": false
            }
        },
        {
            "name": RENDER_SLICE_TOOL,
            "title": "Render a slice",
            "description": "Render an axial, coronal, or sagittal slice as an 8-bit grayscale PNG plus JSON metadata (plane, index, width/height, mm_per_pixel, window, and patient directions at screen edges). Images are capped on the long side (default 768 px) and mm_per_pixel matches the returned PNG.",
            "inputSchema": {
                "type": "object",
                "properties": Value::Object(render_slice_props),
                "required": ["series_uid", "plane", "index"]
            },
            "annotations": {
                "readOnlyHint": true,
                "destructiveHint": false,
                "idempotentHint": true,
                "openWorldHint": false
            }
        },
        {
            "name": RENDER_MIP_TOOL,
            "title": "Render a maximum-intensity projection",
            "description": "Render a maximum-intensity projection along the selected plane's normal axis as an 8-bit grayscale PNG plus JSON metadata (plane, null index, width/height, mm_per_pixel, window, and patient directions at screen edges). Images are capped on the long side (default 768 px) and mm_per_pixel matches the returned PNG.",
            "inputSchema": {
                "type": "object",
                "properties": Value::Object(render_mip_props),
                "required": ["series_uid", "plane"]
            },
            "annotations": {
                "readOnlyHint": true,
                "destructiveHint": false,
                "idempotentHint": true,
                "openWorldHint": false
            }
        },
        {
            "name": PROBE_VOXEL_TOOL,
            "title": "Probe a voxel",
            "description": "Return the rescaled value, patient-space millimetre position, and voxel used for native voxel coordinates (x=column, y=row, z=slice) or for image pixel coordinates supplied together with the render they refer to (plane, index, size; use x/y or column/row in that rendered image).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "directory": directory_schema,
                    "series_uid": {"type": "string"},
                    "x": {"type": "integer", "minimum": 0},
                    "y": {"type": "integer", "minimum": 0},
                    "z": {"type": "integer", "minimum": 0},
                    "column": {"type": "integer", "minimum": 0},
                    "row": {"type": "integer", "minimum": 0},
                    "plane": {"type": "string", "enum": ["axial", "coronal", "sagittal"]},
                    "index": {"type": "integer", "minimum": 0},
                    "size": {"description": "Size {width,height} of the render being referred to."},
                    "max_size": max_size_schema.clone(),
                    "detail": detail_schema.clone()
                },
                "required": ["series_uid"]
            },
            "annotations": {
                "readOnlyHint": true,
                "destructiveHint": false,
                "idempotentHint": true,
                "openWorldHint": false
            }
        },
        {
            "name": REGION_STATISTICS_TOOL,
            "title": "Native-slice region statistics",
            "description": "Compute min, max, mean, population standard deviation, count and area in mm2 of a rectangle or circle in rescaled units. Coordinates are native slice pixels, or rendered-image pixels when plane, index, and size of the render are supplied (the mapped native voxel region is returned). Circles extending outside the slice/image are rejected rather than silently clipped.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "directory": directory_schema,
                    "series_uid": {"type": "string"},
                    "slice": {"type": "integer", "minimum": 0, "description": "Native slice index."},
                    "shape": {"type": "string", "enum": ["rectangle", "circle"]},
                    "x": {"type": "integer", "minimum": 0},
                    "y": {"type": "integer", "minimum": 0},
                    "width": {"type": "integer", "minimum": 1},
                    "height": {"type": "integer", "minimum": 1},
                    "x0": {"type": "integer", "minimum": 0},
                    "y0": {"type": "integer", "minimum": 0},
                    "x1": {"type": "integer", "minimum": 1},
                    "y1": {"type": "integer", "minimum": 1},
                    "center_x": {"type": "number"},
                    "center_y": {"type": "number"},
                    "radius": {"type": "number", "exclusiveMinimum": 0},
                    "radius_mm": {"type": "number", "exclusiveMinimum": 0},
                    "plane": {"type": "string", "enum": ["axial", "coronal", "sagittal"]},
                    "index": {"type": "integer", "minimum": 0},
                    "size": {"description": "Size {width,height} of the render being referred to."},
                    "max_size": max_size_schema.clone(),
                    "detail": detail_schema.clone()
                },
                "required": ["series_uid", "shape"]
            },
            "annotations": {
                "readOnlyHint": true,
                "destructiveHint": false,
                "idempotentHint": true,
                "openWorldHint": false
            }
        },
        {
            "name": VOLUME_EXTREMA_TOOL,
            "title": "Volume or box maximum and minimum",
            "description": "Find the maximum and minimum rescaled values of a whole volume or an x0,y0,z0..x1,y1,z1 box (x1/y1/z1 exclusive), returning each value with its native voxel and patient-space millimetre position.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "directory": directory_schema,
                    "series_uid": {"type": "string"},
                    "box": {"description": "{x0,y0,z0,x1,y1,z1}, {x,y,z,width,height,depth}, [x0,y0,z0,x1,y1,z1], or comma-separated string."},
                    "x0": {"type": "integer", "minimum": 0},
                    "y0": {"type": "integer", "minimum": 0},
                    "z0": {"type": "integer", "minimum": 0},
                    "x1": {"type": "integer", "minimum": 1},
                    "y1": {"type": "integer", "minimum": 1},
                    "z1": {"type": "integer", "minimum": 1},
                    "detail": detail_schema.clone()
                },
                "required": ["series_uid"]
            },
            "annotations": {
                "readOnlyHint": true,
                "destructiveHint": false,
                "idempotentHint": true,
                "openWorldHint": false
            }
        },
        {
            "name": LINE_PROFILE_TOOL,
            "title": "Line profile between two points",
            "description": "Sample rescaled values along a straight line between two voxel or patient-space millimetre points, returning each sample's patient position, nearest voxel, value, and cumulative distance in millimetres plus the total length_mm.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "directory": directory_schema,
                    "series_uid": {"type": "string"},
                    "start": {"description": "Start point {x,y,z} voxel indices or {patient_mm:[x,y,z]}."},
                    "end": {"description": "End point {x,y,z} voxel indices or {patient_mm:[x,y,z]}."},
                    "start_mm": {"description": "Start patient-space point [x,y,z] in mm."},
                    "end_mm": {"description": "End patient-space point [x,y,z] in mm."},
                    "step_mm": {"type": "number", "exclusiveMinimum": 0},
                    "samples": {"type": "integer", "minimum": 2},
                    "detail": detail_schema.clone()
                },
                "required": ["series_uid"]
            },
            "annotations": {
                "readOnlyHint": true,
                "destructiveHint": false,
                "idempotentHint": true,
                "openWorldHint": false
            }
        },
        {
            "name": DOCTOR_TOOL,
            "title": "Study health check",
            "description": "Check a received DICOM folder, disc or .zip by decoding every image, and report what is inside and what is wrong. verdict_code is ok, notice, problem, unusable, unchecked (Trasluz cannot read it, which does not mean the copy is bad) or no_studies; each issue has a severity: defect (the copy is bad), notice (worth knowing) or info (normal). Only defects justify asking for another copy, and only then is request_text filled in. Includes advice and how to view the images. Previews and a self-contained HTML report only if asked for: they are long, and previews may contain burned-in text. Identity values are never returned; completeness cannot be determined and no medical interpretation is provided.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "directory": {
                        "type": "string",
                        "description": "Folder relative to the server root, opaque directory id, or relative path to a .zip file (default '.')."
                    },
                    "lang": {
                        "type": "string",
                        "enum": Language::ALL.map(Language::code),
                        "description": "Language of the texts of the report (default 'en'). Keys and codes are always the same."
                    },
                    "include_thumbnails": {
                        "type": "boolean",
                        "description": "A PNG preview of each series as a data URI in thumbnail_data_uri (default false). Some 1,500 characters each, or more."
                    },
                    "include_html": {
                        "type": "boolean",
                        "description": "The report as a page in html_report, with previews if include_thumbnails is true too (default false). Over 30,000 characters."
                    }
                }
            },
            "annotations": {
                "readOnlyHint": true,
                "destructiveHint": false,
                "idempotentHint": true,
                "openWorldHint": false
            }
        }
    ])
}

pub(super) fn insert_diffusion_json(map: &mut Map<String, Value>, volume: &Volume) {
    if let Some(b_value) = volume.diffusion_b_value {
        map.insert("b_value".to_string(), json!(b_value));
        map.insert("diffusion_b_value".to_string(), json!(b_value));
    }
    if let Some(gradient) = volume.diffusion_gradient_orientation {
        map.insert(
            "diffusion_gradient_orientation".to_string(),
            json!(gradient),
        );
        map.insert("diffusion_gradient".to_string(), json!(gradient));
    }
}

pub(super) fn is_allow_listed_body_part(value: &str) -> bool {
    matches!(
        value.trim().to_ascii_uppercase().as_str(),
        "ABDOMEN"
            | "ABDOMENPELVIS"
            | "ADRENAL"
            | "ANKLE"
            | "AORTA"
            | "ARM"
            | "AXILLA"
            | "BLADDER"
            | "BRAIN"
            | "BREAST"
            | "CALF"
            | "CAROTID"
            | "CHEST"
            | "CLAVICLE"
            | "COCHLEA"
            | "COLON"
            | "CORNEA"
            | "CSPINE"
            | "ELBOW"
            | "EXTREMITY"
            | "EYE"
            | "FACE"
            | "FEMUR"
            | "FINGER"
            | "FOOT"
            | "FOREARM"
            | "GALLBLADDER"
            | "HAND"
            | "HEAD"
            | "HEADNECK"
            | "HEART"
            | "HIP"
            | "ILIAC"
            | "JAW"
            | "KNEE"
            | "KIDNEY"
            | "LARYNX"
            | "LEG"
            | "LIVER"
            | "LSPINE"
            | "LUNG"
            | "MANDIBLE"
            | "MASTOID"
            | "MAXILLA"
            | "NECK"
            | "NOSE"
            | "ORBIT"
            | "OVARY"
            | "PANCREAS"
            | "PAROTID"
            | "PELVIS"
            | "PENIS"
            | "PITUITARY"
            | "PROSTATE"
            | "RADIUS"
            | "RECTUM"
            | "RIB"
            | "SACRUM"
            | "SCAPULA"
            | "SHOULDER"
            | "SKULL"
            | "SPINE"
            | "SPINE LUMBAR"
            | "SPINE THORACIC"
            | "SPLEEN"
            | "STERNUM"
            | "THIGH"
            | "THORAX"
            | "THYROID"
            | "TIBIA"
            | "TOE"
            | "TSPINE"
            | "ULNA"
            | "URETER"
            | "URETHRA"
            | "UTERUS"
            | "VAGINA"
            | "WHOLEBODY"
            | "WRIST"
    )
}

pub(super) const DICOM_MODALITIES: &[&str] = &[
    "AR", "AS", "AU", "BDUS", "BI", "BMD", "CR", "CT", "DG", "DOC", "DX", "ECG", "EPS", "ES",
    "FID", "FL", "FS", "GM", "HC", "HD", "IO", "IVOCT", "IVUS", "KO", "KOS", "LEN", "LS", "MG",
    "MR", "NM", "OAM", "OCT", "OP", "OPR", "OPT", "OPTBSV", "OPTENF", "OPV", "OT", "OTS", "PA",
    "PR", "PT", "PX", "REG", "RESP", "RF", "RG", "RTDOSE", "RTIMAGE", "RTPLAN", "RTRECORD",
    "RTSTRUCT", "SC", "SEG", "SM", "SMR", "SR", "SRF", "US", "VA", "XA", "XC",
];

pub(super) const MODALITY_TOKEN_POOL: &[&str] = &[
    "AR", "AS", "AU", "BDUS", "BI", "BMD", "CR", "DG", "DOC", "DX", "ECG", "EPS", "ES", "FID",
    "FL", "FS", "GM", "HC", "HD", "IO", "IVOCT", "IVUS", "KO", "KOS", "LEN", "LS", "MG", "NM",
    "OAM", "OCT", "OP", "OPR", "OPT", "OPTBSV", "OPTENF", "OPV", "OT", "OTS", "PA", "PR", "PT",
    "PX", "REG", "RESP", "RF", "RG", "RTDOSE", "RTIMAGE", "RTPLAN", "RTRECORD", "RTSTRUCT", "SC",
    "SEG", "SM", "SMR", "SR", "SRF", "US", "VA", "XA", "XC",
];

pub(super) fn is_valid_dicom_uid(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 64
        && !value.starts_with('.')
        && !value.ends_with('.')
        && value
            .split('.')
            .all(|part| !part.is_empty() && part.chars().all(|ch| ch.is_ascii_digit()))
}

pub(super) fn is_valid_modality_code(value: &str) -> bool {
    DICOM_MODALITIES.contains(&value)
}

pub(super) fn safe_warning(warning: &str) -> String {
    if warning.starts_with("ignoring malformed optional ") {
        warning
            .split_once(": ")
            .map(|(head, _)| head.to_string())
            .unwrap_or_else(|| "ignoring malformed optional metadata".to_string())
    } else {
        warning.to_string()
    }
}

pub(super) fn output_warnings(warnings: &[String], show_free_text: bool) -> Vec<String> {
    if show_free_text {
        warnings.to_vec()
    } else {
        warnings.iter().map(|w| safe_warning(w)).collect()
    }
}

pub(super) fn volume_series_json(
    volume: &Volume,
    _detail: bool,
    show_free_text: bool,
    directory: Option<&str>,
    uid: &str,
    modality: &str,
    study_uid: Option<&str>,
) -> Value {
    let mut map = Map::new();
    map.insert("uid".to_string(), json!(uid));
    if let Some(directory) = directory {
        map.insert("directory".to_string(), json!(directory));
    }
    map.insert("modality".to_string(), json!(modality));
    map.insert("rows".to_string(), json!(volume.rows));
    map.insert("cols".to_string(), json!(volume.cols));
    map.insert("slices".to_string(), json!(volume.slices));
    let spacing = if volume.color && !volume.has_geometry {
        [0.0, 0.0, 0.0]
    } else {
        volume.spacing_mm
    };
    map.insert("spacing_mm".to_string(), json!(spacing));
    let warnings: Vec<String> = if show_free_text {
        volume.warnings.clone()
    } else {
        volume.warnings.iter().map(|w| safe_warning(w)).collect()
    };
    map.insert("warnings".to_string(), json!(warnings));
    if volume.color {
        map.insert("color".to_string(), json!(true));
        map.insert("measurable".to_string(), json!(false));
        map.insert("geometry_available".to_string(), json!(volume.has_geometry));
        if let Some(photometric) = &volume.photometric_interpretation {
            map.insert("photometric_interpretation".to_string(), json!(photometric));
        }
    }
    if show_free_text {
        if let Some(description) = &volume.description {
            map.insert("description".to_string(), json!(description));
        }
        if let Some(description) = &volume.series_description {
            map.insert("series_description".to_string(), json!(description));
        }
        if let Some(description) = &volume.study_description {
            map.insert("study_description".to_string(), json!(description));
        }
    }
    if let Some(body_part) = &volume.body_part
        && (show_free_text || is_allow_listed_body_part(body_part))
    {
        let value = if show_free_text {
            body_part.clone()
        } else {
            body_part.trim().to_ascii_uppercase()
        };
        map.insert("body_part".to_string(), json!(value));
    }
    if let Some(study_uid) = study_uid {
        map.insert("study_uid".to_string(), json!(study_uid));
    }
    insert_diffusion_json(&mut map, volume);
    Value::Object(map)
}

pub(super) fn study_series_json(
    volume: &Volume,
    detail: bool,
    show_free_text: bool,
    directory: Option<&str>,
    uid: &str,
    modality: &str,
) -> Value {
    let mut map = Map::new();
    map.insert("uid".to_string(), json!(uid));
    if let Some(directory) = directory {
        map.insert("directory".to_string(), json!(directory));
    }
    map.insert("modality".to_string(), json!(modality));
    if show_free_text {
        if let Some(description) = &volume.series_description {
            map.insert("description".to_string(), json!(description));
            map.insert("series_description".to_string(), json!(description));
        } else if let Some(description) = &volume.description {
            map.insert("description".to_string(), json!(description));
        }
        if let Some(split_description) = &volume.description {
            map.insert("split_description".to_string(), json!(split_description));
        }
    }
    if let Some(body_part) = &volume.body_part
        && (show_free_text || is_allow_listed_body_part(body_part))
    {
        let value = if show_free_text {
            body_part.clone()
        } else {
            body_part.trim().to_ascii_uppercase()
        };
        map.insert("body_part".to_string(), json!(value));
    }
    map.insert("rows".to_string(), json!(volume.rows));
    map.insert("cols".to_string(), json!(volume.cols));
    map.insert("slices".to_string(), json!(volume.slices));
    let spacing = if volume.color && !volume.has_geometry {
        [0.0, 0.0, 0.0]
    } else {
        volume.spacing_mm
    };
    map.insert("spacing_mm".to_string(), json!(spacing));
    if volume.color {
        map.insert("color".to_string(), json!(true));
        map.insert("measurable".to_string(), json!(false));
        map.insert("geometry_available".to_string(), json!(volume.has_geometry));
        if let Some(photometric) = &volume.photometric_interpretation {
            map.insert("photometric_interpretation".to_string(), json!(photometric));
        }
    }
    let mut warnings = output_warnings(&volume.warnings, show_free_text);
    if !detail {
        warnings.retain(|warning| tells_of_a_mixture(warning));
    }
    if detail || !warnings.is_empty() {
        map.insert("warnings".to_string(), json!(warnings));
    }
    insert_diffusion_json(&mut map, volume);
    Value::Object(map)
}
