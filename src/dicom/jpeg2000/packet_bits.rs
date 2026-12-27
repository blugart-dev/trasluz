use super::j2k_error;
use crate::error::Error;

pub(super) struct PacketBitReader<'a> {
    data: &'a [u8],
    byte_pos: usize,
    current: u8,
    bit_pos: u8,
    last_byte_was_ff: bool,
}

impl<'a> PacketBitReader<'a> {
    pub(super) fn new_at(data: &'a [u8], byte_pos: usize, bit_offset: u8) -> Result<Self, Error> {
        let current = *data
            .get(byte_pos)
            .ok_or_else(|| j2k_error("truncated packet header"))?;
        Ok(Self {
            data,
            byte_pos,
            current,
            bit_pos: bit_offset,
            last_byte_was_ff: bit_offset == 0 && current == 0xFF,
        })
    }

    fn load_next(&mut self) -> Result<(), Error> {
        let next_pos = self.byte_pos + 1;
        let byte = *self
            .data
            .get(next_pos)
            .ok_or_else(|| j2k_error("truncated packet header"))?;
        if self.last_byte_was_ff {
            if byte & 0x80 != 0 {
                return Err(j2k_error(
                    "packet header bit stuffing missing after 0xFF byte",
                ));
            }
            // Skip the stuffed 0 MSB and start at bit 1 (from the MSB).
            self.bit_pos = 1;
        } else {
            self.bit_pos = 0;
        }
        self.current = byte;
        self.byte_pos = next_pos;
        self.last_byte_was_ff = byte == 0xFF;
        Ok(())
    }

    pub(super) fn bit(&mut self) -> Result<u8, Error> {
        if self.bit_pos >= 8 {
            self.load_next()?;
        }
        let shift = 7 - self.bit_pos;
        let bit = (self.current >> shift) & 1;
        self.bit_pos += 1;
        Ok(bit)
    }

    pub(super) fn bits(&mut self, count: u32) -> Result<u32, Error> {
        if count > 32 {
            return Err(j2k_error("packet header bit request exceeds 32 bits"));
        }
        let mut value = 0u32;
        for _ in 0..count {
            value = (value << 1) | u32::from(self.bit()?);
        }
        Ok(value)
    }

    pub(super) fn finish_align(&mut self) -> Result<usize, Error> {
        let mut body = self.byte_pos.saturating_add(1);
        if self.current == 0xFF {
            let next = *self
                .data
                .get(body)
                .ok_or_else(|| j2k_error("truncated packet header after 0xFF"))?;
            if next != 0 {
                return Err(j2k_error(
                    "packet header ending with 0xFF is missing stuffed 0x00 byte",
                ));
            }
            body += 1;
        }
        Ok(body)
    }
}

#[derive(Debug, Clone, Default)]
struct TagTreeNode {
    low: u32,
    value: u32,
    known: bool,
}

#[derive(Debug, Clone)]
struct TagTreeLevel {
    width: usize,
    nodes: Vec<TagTreeNode>,
}

#[derive(Debug, Clone)]
pub(super) struct TagTree {
    width: usize,
    height: usize,
    levels: Vec<TagTreeLevel>,
}

impl TagTree {
    pub(super) fn new(width: usize, height: usize) -> Self {
        let mut levels = Vec::new();
        if width > 0 && height > 0 {
            let mut w = width;
            let mut h = height;
            loop {
                levels.push(TagTreeLevel {
                    width: w,
                    nodes: vec![TagTreeNode::default(); w * h],
                });
                if w == 1 && h == 1 {
                    break;
                }
                w = w.div_ceil(2);
                h = h.div_ceil(2);
            }
        }
        Self {
            width,
            height,
            levels,
        }
    }

    /// The highest level at which a node over this leaf is already known to
    /// reach the threshold: `decode` would read nothing for any leaf under it.
    pub(super) fn rests(&self, leaf_x: usize, leaf_y: usize, threshold: u32) -> Option<usize> {
        self.levels
            .iter()
            .enumerate()
            .rev()
            .find_map(|(level, info)| {
                let node = &info.nodes[(leaf_y >> level) * info.width + (leaf_x >> level)];
                (node.low.max(node.value) >= threshold).then_some(level)
            })
    }

    pub(super) fn decode(
        &mut self,
        leaf_x: usize,
        leaf_y: usize,
        threshold: u32,
        reader: &mut PacketBitReader<'_>,
    ) -> Result<u32, Error> {
        if self.levels.is_empty() || leaf_x >= self.width || leaf_y >= self.height {
            return Err(j2k_error("tag tree leaf index out of range"));
        }
        let mut path = Vec::with_capacity(self.levels.len());
        let mut x = leaf_x;
        let mut y = leaf_y;
        for (level, info) in self.levels.iter().enumerate() {
            let index = y
                .checked_mul(info.width)
                .and_then(|base| base.checked_add(x))
                .ok_or_else(|| j2k_error("tag tree index overflow"))?;
            if index >= info.nodes.len() {
                return Err(j2k_error("tag tree node index out of range"));
            }
            path.push((level, index));
            x /= 2;
            y /= 2;
        }
        let mut low = 0u32;
        for &(level, index) in path.iter().rev() {
            let node = &mut self.levels[level].nodes[index];
            if low > node.low {
                node.low = low;
            } else {
                low = node.low;
            }
            if node.known {
                if low >= threshold {
                    return Ok(threshold);
                }
                if node.value > low {
                    low = node.value;
                }
                if low >= threshold {
                    return Ok(threshold);
                }
            } else {
                while low < threshold {
                    let bit = reader.bit()?;
                    node.low = low;
                    if bit == 1 {
                        node.value = low;
                        node.known = true;
                        break;
                    }
                    low += 1;
                    node.low = low;
                }
                if !node.known {
                    return Ok(threshold);
                }
                if node.value > low {
                    low = node.value;
                }
            }
        }
        let leaf = &self.levels[0].nodes[leaf_y
            .checked_mul(self.levels[0].width)
            .and_then(|base| base.checked_add(leaf_x))
            .ok_or_else(|| j2k_error("tag tree leaf overflow"))?];
        if leaf.known && leaf.value < threshold {
            Ok(leaf.value)
        } else {
            Ok(threshold)
        }
    }
}
