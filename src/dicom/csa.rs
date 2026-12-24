//! Minimal, bounds-checked parser for Siemens CSA Image/Series Header Info.

const MAX_CSA_TAGS: usize = 4096;
const MAX_CSA_ITEMS_PER_TAG: usize = 4096;

#[derive(Debug, Clone, Default)]
pub(crate) struct CsaInfo {
    pub malformed: Option<String>,
    pub number_of_images_in_mosaic: Option<usize>,
    pub slice_normal: Option<[f64; 3]>,
    pub slice_spacing_mm: Option<f64>,
    pub slice_thickness_mm: Option<f64>,
    pub diffusion_b_value: Option<f64>,
    pub diffusion_gradient_orientation: Option<[f64; 3]>,
}

#[derive(Debug, Clone)]
struct CsaTag {
    name: String,
    items: Vec<Vec<u8>>,
}

fn read_u32(data: &[u8], pos: usize) -> Option<u32> {
    let bytes = data.get(pos..pos.checked_add(4)?)?;
    Some(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
}

fn parse_csa_body(
    data: &[u8],
    mut pos: usize,
    tag_count: usize,
    align_items: bool,
) -> Result<(Vec<CsaTag>, usize), String> {
    let mut tags = Vec::with_capacity(tag_count.min(MAX_CSA_TAGS));
    for _ in 0..tag_count {
        let header_end = pos.checked_add(84).ok_or("CSA tag header overflow")?;
        if header_end > data.len() {
            return Err("truncated CSA tag header".to_string());
        }
        let name_bytes = &data[pos..pos + 64];
        let name_end = name_bytes
            .iter()
            .position(|&byte| byte == 0)
            .unwrap_or(name_bytes.len());
        let name = String::from_utf8_lossy(&name_bytes[..name_end])
            .trim()
            .to_string();
        if name.is_empty()
            || name_bytes[..name_end]
                .iter()
                .any(|&byte| !(0x20..=0x7e).contains(&byte))
        {
            return Err("invalid CSA tag name".to_string());
        }
        let item_count = read_i32(data, pos + 76)?;
        if item_count < 0 || item_count as usize > MAX_CSA_ITEMS_PER_TAG {
            return Err(format!("invalid CSA item count {item_count}"));
        }
        pos = header_end;
        let mut items = Vec::with_capacity(item_count as usize);
        for _ in 0..item_count {
            let item_header_end = pos.checked_add(16).ok_or("CSA item header overflow")?;
            if item_header_end > data.len() {
                return Err("truncated CSA item header".to_string());
            }
            let item_len = read_u32(data, pos).ok_or("truncated CSA item length")? as usize;
            pos = item_header_end;
            let item_end = pos.checked_add(item_len).ok_or("CSA item overflow")?;
            if item_end > data.len() {
                return Err("truncated CSA item payload".to_string());
            }
            items.push(data[pos..item_end].to_vec());
            pos = item_end;
            if align_items && !item_len.is_multiple_of(4) {
                let padding = 4 - item_len % 4;
                pos = pos
                    .checked_add(padding)
                    .ok_or("CSA item padding overflow")?;
                if pos > data.len() {
                    return Err("truncated CSA item padding".to_string());
                }
            }
        }
        tags.push(CsaTag { name, items });
    }
    Ok((tags, pos))
}

fn read_i32(data: &[u8], pos: usize) -> Result<i32, String> {
    let bytes = data
        .get(pos..pos.checked_add(4).ok_or("CSA offset overflow")?)
        .ok_or("truncated CSA integer")?;
    Ok(i32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
}

fn parse_csa_tags(data: &[u8]) -> Result<Vec<CsaTag>, String> {
    let (tag_count_pos, body_pos) = if data.starts_with(b"SV10") {
        if data.len() < 16 {
            return Err("truncated CSA2 header".to_string());
        }
        (8usize, 16usize)
    } else {
        if data.len() < 8 {
            return Err("truncated CSA1 header".to_string());
        }
        (0usize, 8usize)
    };
    let tag_count = read_i32(data, tag_count_pos)?;
    if tag_count < 0 || tag_count as usize > MAX_CSA_TAGS {
        return Err(format!("invalid CSA tag count {tag_count}"));
    }
    let tag_count = tag_count as usize;
    let mut candidates: Vec<(Vec<CsaTag>, usize)> = Vec::new();
    let mut errors = Vec::new();
    let mut try_parse =
        |start: usize, align: bool| match parse_csa_body(data, start, tag_count, align) {
            Ok(parsed) => candidates.push(parsed),
            Err(err) => errors.push(err),
        };
    try_parse(body_pos, false);
    try_parse(body_pos, true);
    if !data.starts_with(b"SV10") {
        // Some old CSA1 writers omit the four-byte padding word.
        try_parse(4, false);
    }
    candidates
        .into_iter()
        .max_by_key(|(_, end)| *end)
        .map(|(tags, _)| tags)
        .ok_or_else(|| errors.join("; "))
}

fn find_tag<'a>(tags: &'a [CsaTag], name: &str) -> Option<&'a CsaTag> {
    tags.iter().find(|tag| tag.name.eq_ignore_ascii_case(name))
}

fn tag_text_tokens(tag: &CsaTag) -> Vec<String> {
    let mut tokens = Vec::new();
    for item in &tag.items {
        let end = item
            .iter()
            .rposition(|&byte| byte != 0)
            .map_or(0, |index| index + 1);
        let text = String::from_utf8_lossy(&item[..end]);
        for token in text
            .trim()
            .split(|c: char| c.is_ascii_whitespace() || c == '\\' || c == ',')
        {
            if !token.is_empty() {
                tokens.push(token.to_string());
            }
        }
    }
    tokens
}

fn tag_integer(tag: &CsaTag) -> Option<i64> {
    if let Some(token) = tag_text_tokens(tag).first()
        && let Ok(value) = token.parse::<i64>()
    {
        return Some(value);
    }
    if tag.items.len() == 1 {
        let bytes = &tag.items[0];
        if bytes.len() == 2 {
            return Some(i64::from(u16::from_le_bytes([bytes[0], bytes[1]])));
        }
        if bytes.len() == 4 {
            return Some(i64::from(i32::from_le_bytes([
                bytes[0], bytes[1], bytes[2], bytes[3],
            ])));
        }
    }
    None
}

fn tag_f64_values(tag: &CsaTag) -> Option<Vec<f64>> {
    let tokens = tag_text_tokens(tag);
    if !tokens.is_empty() {
        let parsed: Option<Vec<f64>> = tokens.iter().map(|token| token.parse().ok()).collect();
        if let Some(values) = parsed
            && values.iter().all(|value| value.is_finite())
        {
            return Some(values);
        }
    }
    let mut raw = Vec::new();
    for item in &tag.items {
        raw.extend_from_slice(item);
    }
    if raw.len() >= 8 && raw.len().is_multiple_of(8) {
        let (chunks, _) = raw.as_chunks::<8>();
        let values: Vec<f64> = chunks
            .iter()
            .map(|chunk| f64::from_le_bytes(*chunk))
            .collect();
        if values.iter().all(|value| value.is_finite()) {
            return Some(values);
        }
    }
    if raw.len() >= 4 && raw.len().is_multiple_of(4) {
        let (chunks, _) = raw.as_chunks::<4>();
        let values: Vec<f64> = chunks
            .iter()
            .map(|chunk| f64::from(f32::from_le_bytes(*chunk)))
            .collect();
        if values.iter().all(|value| value.is_finite()) {
            return Some(values);
        }
    }
    None
}

fn first_positive(tags: &[CsaTag], names: &[&str]) -> Option<f64> {
    for name in names {
        if let Some(tag) = find_tag(tags, name)
            && let Some(values) = tag_f64_values(tag)
            && let Some(&value) = values.first()
            && value.is_finite()
            && value > 0.0
        {
            return Some(value);
        }
    }
    None
}

pub(crate) fn parse_csa_info(data: &[u8]) -> CsaInfo {
    let tags = match parse_csa_tags(data) {
        Ok(tags) => tags,
        Err(reason) => {
            return CsaInfo {
                malformed: Some(reason),
                ..CsaInfo::default()
            };
        }
    };
    let number_of_images_in_mosaic = find_tag(&tags, "NumberOfImagesInMosaic")
        .and_then(tag_integer)
        .and_then(|value| usize::try_from(value).ok());
    let slice_normal = find_tag(&tags, "SliceNormalVector")
        .and_then(tag_f64_values)
        .and_then(|values| {
            if values.len() == 3 {
                let vector = [values[0], values[1], values[2]];
                if vector.iter().all(|value| value.is_finite())
                    && vector.iter().map(|value| value * value).sum::<f64>() > 1e-12
                {
                    return Some(vector);
                }
            }
            None
        });
    let slice_spacing_mm = first_positive(
        &tags,
        &["SpacingBetweenSlices", "SliceSpacing", "SliceSpacing_mm"],
    );
    let slice_thickness_mm = first_positive(&tags, &["SliceThickness", "SliceThickness_mm"]);
    let diffusion_b_value = [
        "DiffusionBValue",
        "B_value",
        "BValue",
        "b_value",
        "DiffusionB_value",
    ]
    .iter()
    .find_map(|name| {
        let values = tag_f64_values(find_tag(&tags, name)?)?;
        values
            .into_iter()
            .find(|value| value.is_finite() && *value >= 0.0)
    });
    let diffusion_gradient_orientation = [
        "DiffusionGradientDirection",
        "DiffusionGradientOrientation",
        "DiffusionGradientVector",
        "DiffusionGradient",
    ]
    .iter()
    .find_map(|name| {
        let values = tag_f64_values(find_tag(&tags, name)?)?;
        let vector = [*values.first()?, *values.get(1)?, *values.get(2)?];
        vector
            .iter()
            .all(|value| value.is_finite())
            .then_some(vector)
    });
    CsaInfo {
        malformed: None,
        number_of_images_in_mosaic,
        slice_normal,
        slice_spacing_mm,
        slice_thickness_mm,
        diffusion_b_value,
        diffusion_gradient_orientation,
    }
}
