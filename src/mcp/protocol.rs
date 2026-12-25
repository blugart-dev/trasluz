use std::io::{self, BufRead, Write};

use serde_json::{Value, json};

use crate::render::{RenderedImage, encode_png};

use super::{LATEST_PROTOCOL_VERSION, SUPPORTED_PROTOCOL_VERSIONS};

pub(super) fn base64_encode(data: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b0 = chunk[0];
        out.push(TABLE[(b0 >> 2) as usize] as char);
        match chunk.len() {
            1 => {
                out.push(TABLE[((b0 & 0x03) << 4) as usize] as char);
                out.push('=');
                out.push('=');
            }
            2 => {
                let b1 = chunk[1];
                out.push(TABLE[(((b0 & 0x03) << 4) | (b1 >> 4)) as usize] as char);
                out.push(TABLE[((b1 & 0x0F) << 2) as usize] as char);
                out.push('=');
            }
            _ => {
                let b1 = chunk[1];
                let b2 = chunk[2];
                out.push(TABLE[(((b0 & 0x03) << 4) | (b1 >> 4)) as usize] as char);
                out.push(TABLE[(((b1 & 0x0F) << 2) | (b2 >> 6)) as usize] as char);
                out.push(TABLE[(b2 & 0x3F) as usize] as char);
            }
        }
    }
    out
}

pub(super) fn success_response(id: Value, result: Value) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "result": result})
}

pub(super) fn error_response(id: Value, code: i64, message: &str) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": {"code": code, "message": message}
    })
}

pub(super) fn tool_text(text: impl Into<String>) -> Value {
    json!({"content": [{"type": "text", "text": text.into()}]})
}

pub(super) fn tool_error(message: impl Into<String>) -> Value {
    json!({
        "content": [{"type": "text", "text": message.into()}],
        "isError": true
    })
}

pub(super) fn tool_image_and_text(
    image: &RenderedImage,
    metadata: &Value,
) -> Result<Value, String> {
    let png = encode_png(image).map_err(|err| err.to_string())?;
    let text = serde_json::to_string(metadata)
        .map_err(|err| format!("JSON serialization failed: {err}"))?;
    Ok(json!({
        "content": [
            {
                "type": "image",
                "data": base64_encode(&png),
                "mimeType": "image/png"
            },
            {"type": "text", "text": text}
        ]
    }))
}

pub(super) fn negotiate_protocol_version(requested: &str) -> &'static str {
    SUPPORTED_PROTOCOL_VERSIONS
        .iter()
        .copied()
        .find(|version| *version == requested)
        .unwrap_or(LATEST_PROTOCOL_VERSION)
}
pub(super) fn write_json_line<W: Write>(writer: &mut W, value: &Value) -> io::Result<()> {
    let text = serde_json::to_string(value)
        .map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err))?;
    writer.write_all(text.as_bytes())?;
    writer.write_all(b"\n")?;
    writer.flush()
}

pub(super) enum LineRead {
    Eof,
    TooLong,
    Line(Vec<u8>),
}

pub(super) fn read_message_line<R: BufRead>(
    reader: &mut R,
    max_len: usize,
) -> io::Result<LineRead> {
    let mut line = Vec::new();
    let mut too_long = false;
    loop {
        let buffer = reader.fill_buf()?;
        if buffer.is_empty() {
            if too_long {
                return Ok(LineRead::TooLong);
            }
            if line.is_empty() {
                return Ok(LineRead::Eof);
            }
            return Ok(LineRead::Line(line));
        }
        let newline = buffer.iter().position(|&byte| byte == b'\n');
        let take = newline.map(|index| index + 1).unwrap_or(buffer.len());
        if !too_long {
            if line.len().saturating_add(take) > max_len {
                too_long = true;
                line.clear();
            } else {
                line.extend_from_slice(&buffer[..take]);
            }
        }
        reader.consume(take);
        if newline.is_some() {
            return Ok(if too_long {
                LineRead::TooLong
            } else {
                LineRead::Line(line)
            });
        }
    }
}
