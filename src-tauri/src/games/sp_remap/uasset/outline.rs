//! Recover the missing tangent-space outline normals on imported SP bodies.
//! Validate the entire inline layout before touching any vertex colors.
use super::{Reader, Result};
use std::ops::Range;

mod normals;
#[cfg(test)]
mod tests;

pub(super) fn is_body(slot: &str, material: Option<&str>) -> bool {
    // "Body01_A01" is typically clothing. A named Body slot can have a custom
    // material, and a skin material may be assigned to a user-defined slot.
    fn skin(name: &str) -> bool {
        name.split('_').any(|token| {
            token
                .trim_end_matches(|c: char| c.is_ascii_digit())
                .eq_ignore_ascii_case("skin")
        })
    }
    slot.eq_ignore_ascii_case("Body") || skin(slot) || material.is_some_and(skin)
}

struct Section {
    material: usize,
    indices: Range<usize>,
    vertices: Range<usize>,
    disabled: bool,
}

fn section(r: &mut Reader) -> Result<Section> {
    let flags = r.take(2)?;
    if flags[0] != 5 || flags[1] > 1 {
        return Err("无法识别分区裁剪标记".into());
    }
    let material = r.u16()? as usize;
    let first = r.count()?;
    let triangles = r.count()?;
    r.flag()?; // recompute tangents
    r.byte()?; // tangent mask channel
    r.flag()?; // cast shadow
    r.flag()?; // visible in ray tracing
    let base = r.count()?;
    for _ in 0..r.checked_count(4)? {
        r.array(64)?; // cloth mapping by LOD
    }
    r.array(2)?; // bone map
    let count = r.count()?;
    r.skip(4 + 2 + 20)?; // max influences, cloth index and clothing data
    if flags[1] == 0 {
        r.array(4)?;
        r.array(8)?;
    }
    Ok(Section {
        material,
        indices: first..first + triangles * 3,
        vertices: base..base + count,
        disabled: r.flag()?,
    })
}

fn strip(r: &mut Reader) -> Result<()> {
    if r.take(2)? != [5, 0] {
        return Err("不支持的缓冲区裁剪标记".into());
    }
    Ok(())
}

fn bulk<'a>(r: &mut Reader<'a>, stride: usize, count: usize) -> Result<&'a [u8]> {
    if r.count()? != stride || r.checked_count(stride)? != count {
        return Err("顶点缓冲区长度不匹配".into());
    }
    r.take(count * stride)
}

struct Patch {
    offset: usize,
    colors: Vec<[u8; 2]>,
}

// A constant B/A that decodes into the back hemisphere is a missing or
// malformed outline normal. Never replace a varying or front-facing field.
fn needs_repair(colors: &[u8]) -> bool {
    let Some(first) = colors.first_chunk::<4>() else {
        return false;
    };
    let [blue, _, _, alpha] = *first;
    let magnitude = |c: u8| (2 * i32::from(c) - 255).abs();
    magnitude(blue) + magnitude(alpha) > 255
        && colors
            .chunks_exact(4)
            .all(|c| c[0] == blue && c[3] == alpha)
}

fn lod(r: &mut Reader, body_slots: &[bool], patches: &mut Vec<Patch>) -> Result<()> {
    strip(r)?;
    if r.flag()? || !r.flag()? {
        return Err("仅支持未剔除的内联 LOD".into());
    }
    r.array(2)?; // required bones
    let sections = (0..r.checked_count(71)?)
        .map(|_| section(r))
        .collect::<Result<Vec<_>>>()?;
    r.array(2)?; // active bones
    let length = r.count()?;
    let start = r.pos;
    let stream = r.take(length)?;
    if !stream.ends_with(&[5, 1]) {
        return Err("不支持的 LOD 尾部".into());
    }
    let mut s = Reader::new(stream);
    strip(&mut s)?;
    let width = s.byte()? as usize;
    if !matches!(width, 2 | 4) || s.count()? != width {
        return Err("无法识别分区索引".into());
    }
    let num_indices = s.checked_count(width)?;
    let indices = s.take(num_indices * width)?;
    let mut previous = (0, 0);
    if s.count()? != 12 {
        return Err("不支持的位置缓冲区".into());
    }
    let vertices = s.count()?;
    let positions = bulk(&mut s, 12, vertices)?;
    for part in &sections {
        if part.material >= body_slots.len()
            || part.indices.start < previous.0
            || part.vertices.start < previous.1
            || part.indices.end > num_indices
            || part.vertices.end > vertices
        {
            return Err("分区材质、索引或顶点范围无效".into());
        }
        previous = (part.indices.end, part.vertices.end);
        for bytes in
            indices[part.indices.start * width..part.indices.end * width].chunks_exact(width)
        {
            let index = if width == 2 {
                u16::from_le_bytes(bytes.try_into().unwrap()) as usize
            } else {
                u32::from_le_bytes(bytes.try_into().unwrap()) as usize
            };
            if !part.vertices.contains(&index) {
                return Err("分区引用了范围外的顶点".into());
            }
        }
    }
    strip(&mut s)?;
    let uv_sets = s.count()?;
    if !(1..=8).contains(&uv_sets) || s.count()? != vertices {
        return Err("顶点属性数量不匹配".into());
    }
    let uv_stride = if s.flag()? { 8 } else { 4 };
    let tangent_stride = if s.flag()? { 16 } else { 8 };
    let tangents = bulk(&mut s, tangent_stride, vertices)?;
    bulk(&mut s, uv_stride, vertices * uv_sets)?;

    // Skin weight data and lookup always precede the optional color buffer.
    strip(&mut s)?;
    s.flag()?;
    s.count()?;
    let weights = s.count()?;
    if s.count()? != vertices {
        return Err("蒙皮权重顶点数不匹配".into());
    }
    let weight_stride = 2 + usize::from(s.flag()?) + usize::from(s.flag()?);
    bulk(&mut s, 1, weights * weight_stride)?;
    strip(&mut s)?;
    let lookup = s.count()?;
    bulk(&mut s, 4, lookup)?;
    if !stream[s.pos..].starts_with(&[5, 0]) {
        return Ok(()); // No vertex color buffer.
    }
    strip(&mut s)?;
    if s.count()? != 4 || s.count()? != vertices {
        return Err("顶点色缓冲区头无效".into());
    }
    let colors = bulk(&mut s, 4, vertices)?;
    let offset = start + s.pos - colors.len();
    for part in sections {
        // Unused skin slots may be kept alive by a single placeholder triangle.
        if part.disabled || !body_slots[part.material] || part.indices.len() <= 3 {
            continue;
        }
        let range = part.vertices;
        if !needs_repair(&colors[range.start * 4..range.end * 4]) {
            continue;
        }
        let mut points = Vec::with_capacity(range.len());
        let mut frames = Vec::with_capacity(range.len());
        for i in range.clone() {
            let mut p = Reader::at(positions, i * 12)?;
            points.push([
                f32::from_bits(p.u32()?),
                f32::from_bits(p.u32()?),
                f32::from_bits(p.u32()?),
            ]);
            let mut t = Reader::at(tangents, i * tangent_stride)?;
            let mut frame = [0; 8];
            for x in &mut frame {
                *x = if tangent_stride == 8 {
                    t.byte()? as i8 as i16
                } else {
                    t.u16()? as i16
                };
            }
            frames.push(frame);
        }
        let colors = normals::encode(&points, &frames).ok_or("无法计算描边法线")?;
        patches.push(Patch {
            offset: offset + range.start * 4,
            colors,
        });
    }
    Ok(())
}

pub(super) fn repair(data: &mut [u8], body_slots: &[bool]) -> Result<usize> {
    let mut r = Reader::new(data);
    if !r.flag()? {
        return Ok(0);
    }
    let count = r.count()?;
    if !(1..=255).contains(&count) {
        return Err("无法识别 LOD 数量".into());
    }
    let mut patches = Vec::new();
    for _ in 0..count {
        lod(&mut r, body_slots, &mut patches)?;
    }
    let footer = r.take(6)?;
    if r.remaining() != 0
        || footer[0] as usize != count
        || footer[1] < footer[0]
        || footer[2..] != [0; 4]
    {
        return Err("无法确认内联 LOD 边界".into());
    }
    let mut changed = 0;
    for patch in patches {
        changed += patch.colors.len();
        for (pixel, [blue, alpha]) in data[patch.offset..].chunks_exact_mut(4).zip(patch.colors) {
            pixel[0] = blue; // FColor is serialized in BGRA order.
            pixel[3] = alpha;
        }
    }
    Ok(changed)
}
