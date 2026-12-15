//! Silver Palace writes an empty render resource between the final inline LOD
//! and the two LOD counters. Its bulk index refers to the legacy resource table
//! that retoc converts to a Zen BulkDataMap. Never pad to the crash's read size.
use super::{shift, Package, Reader, Remapper, Result, AT_END, CDO, SEPARATE, TAG};

const FOOTER: usize = 6; // NumInlinedLODs, NumNonOptionalLODs, empty DummyObjs
const BLOCK: usize = 62;
const INDEX: usize = 6; // two strip flags + ResourceFlags
const ROW: usize = 44; // FObjectDataResource v1

fn render_block(index: u32) -> [u8; BLOCK] {
    let mut bytes = [0; BLOCK];
    bytes[0] = 5; // strip editor-only and cooking data, preserve audiovisual data
    bytes[INDEX..INDEX + 4].copy_from_slice(&index.to_le_bytes());
    bytes
}

fn resource_row(owner: usize, insertion: usize) -> [u8; ROW] {
    let mut row = [0; ROW];
    // Each original mesh's zero-size payload starts right after its index.
    // The offset is relative to this export, excluding the header and any
    // preceding exports (e.g. AnimCurveMetaData).
    let offset = (insertion + INDEX + 4) as i64;
    row[4..12].copy_from_slice(&offset.to_le_bytes());
    row[12..20].copy_from_slice(&(-1i64).to_le_bytes());
    row[36..40].copy_from_slice(&((owner + 1) as i32).to_le_bytes());
    row
}

// Check the actual index and position buffers. The same strip flags and zero
// counts occur in other parts of a mesh and alone do not establish a boundary.
fn valid_buffers(stream: &[u8]) -> Result<bool> {
    let mut r = Reader::new(stream);
    if r.take(2)? != [5, 0] {
        return Ok(false);
    }
    let width = r.byte()? as usize;
    if !matches!(width, 2 | 4) || r.count()? != width {
        return Ok(false);
    }
    let count = r.checked_count(width)?;
    if count == 0 || count % 3 != 0 {
        return Ok(false);
    }
    let indices = r.take(count * width)?;
    let stride = r.count()?;
    let vertices = r.count()?;
    if stride != 12 || vertices == 0 || r.count()? != stride || r.checked_count(stride)? != vertices
    {
        return Ok(false);
    }
    r.skip(vertices * stride)?;
    if r.take(2)? != [5, 0] || !(1..=8).contains(&r.count()?) || r.count()? != vertices {
        return Ok(false);
    }
    Ok(indices.chunks_exact(width).all(|bytes| {
        let index = if width == 2 {
            u16::from_le_bytes(bytes.try_into().unwrap()) as usize
        } else {
            u32::from_le_bytes(bytes.try_into().unwrap()) as usize
        };
        index < vertices
    }))
}

fn check_lod(bytes: &[u8]) -> Result<()> {
    if !bytes.ends_with(&[5, 1]) {
        return Err("末级 LOD 的半边数据标记不匹配".into());
    }
    // BuffersSize immediately precedes SerializeStreamedData. Require a
    // unique buffer sequence that ends *exactly* at our insertion point.
    let mut matches = bytes.windows(6).enumerate().filter(|(pos, b)| {
        b[4..] == [5, 0]
            && u32::from_le_bytes(b[..4].try_into().unwrap()) as usize == bytes.len() - pos - 4
            && valid_buffers(&bytes[pos + 4..]).unwrap_or(false)
    });
    if matches.next().is_none() || matches.next().is_some() {
        return Err("无法唯一确认末级内联 LOD 的缓冲区边界".into());
    }
    Ok(())
}

fn write_count(header: &mut [u8], pos: usize, value: usize) -> Result<()> {
    let n = i32::try_from(value).map_err(|_| "骨骼网格包头计数溢出")?;
    header[pos..pos + 4].copy_from_slice(&n.to_le_bytes());
    Ok(())
}

impl Package {
    pub(in super::super) fn resource_table(&self, header: &[u8]) -> Result<(usize, usize)> {
        if self.resources == -1 {
            return Ok((header.len(), 0));
        }
        let start = self.resources as usize;
        let mut r = Reader::at(header, start)?;
        if r.u32()? != 1 {
            return Err("不支持的骨骼网格数据资源表版本".into());
        }
        let count = r.checked_count(ROW)?;
        if count * ROW != r.remaining() {
            return Err("数据资源表未位于包头末尾，不能安全扩展".into());
        }
        Ok((start, count))
    }

    fn mesh_ready(&self, header: &[u8], data: &[u8], meshes: &[usize]) -> Result<bool> {
        if !data.ends_with(&TAG) {
            return Err(".uexp 缺少结尾 PACKAGE_FILE_TAG".into());
        }
        let (table, count) = self.resource_table(header)?;
        let mut ready = 0;
        for &owner in meshes {
            let e = &self.exports[owner];
            let bytes = data[..data.len() - TAG.len()]
                .get(e.span.clone())
                .filter(|b| b.len() >= BLOCK + FOOTER)
                .ok_or_else(|| format!("{} 骨骼网格导出范围无效", e.name))?;
            let (payload, footer) = bytes.split_at(bytes.len() - FOOTER);
            if footer[0] == 0 || footer[0] > footer[1] || footer[2..] != [0; 4] {
                return Err(format!("{} 不支持的骨骼网格 LOD 计数或尾部数据", e.name));
            }
            let insert = payload.len() - BLOCK;
            let block = &payload[insert..];
            let index = u32::from_le_bytes(block[INDEX..INDEX + 4].try_into().unwrap());
            let lod = if block == render_block(index) {
                if index as usize >= count {
                    return Err(format!("{} 渲染资源索引越界", e.name));
                }
                let row = table + 8 + index as usize * ROW;
                if header[row..row + ROW] != resource_row(owner, insert) {
                    return Err(format!("{} 渲染资源记录与网格不符", e.name));
                }
                ready += 1;
                &payload[..insert]
            } else {
                payload
            };
            check_lod(lod).map_err(|err| format!("{}：{err}", e.name))?;
        }
        if ready != 0 && ready != meshes.len() {
            return Err("同一包中混有已转换与未转换的骨骼网格".into());
        }
        Ok(ready != 0)
    }

    // Only called on the private SP staging copy. Reparse after UPS rewriting
    // since a property change can move both the export and its native tail.
    pub(in super::super) fn prepare(
        &self,
        header: &mut Vec<u8>,
        mut data: Vec<u8>,
        engine: &mut Remapper,
    ) -> Result<Option<Vec<u8>>> {
        let mut meshes = Vec::new();
        for (i, e) in self.exports.iter().enumerate() {
            if e.class < 0
                && e.flags & CDO == 0
                && !e.span.is_empty()
                && self
                    .native_class(e.class)?
                    .is_some_and(|c| c.eq_ignore_ascii_case("SkeletalMesh"))
            {
                meshes.push(i);
            }
        }
        if meshes.is_empty() {
            return self.remap(header, &data, engine);
        }
        let ready = self.mesh_ready(header, &data, &meshes)?;
        let scaled = self.prepare_characters(&mut data, &meshes, engine, ready)?;
        engine.report.scales += scaled;
        if ready {
            // Do not apply the vanilla property map a second time either.
            return Ok((scaled > 0).then_some(data));
        }
        let mut data = self.remap(header, &data, engine)?.unwrap_or(data);
        let pkg = Package::parse(header)?.ok_or("重映射后包头类型发生变化")?;
        pkg.add_resources(header, &mut data, &mut meshes)?;
        let after = Package::parse(header)?.ok_or("写入数据资源后包头类型发生变化")?;
        if !after.mesh_ready(header, &data, &meshes)? {
            return Err("骨骼网格渲染资源校验失败".into());
        }
        engine.report.meshes += meshes.len();
        Ok(Some(data))
    }

    fn add_resources(
        &self,
        header: &mut Vec<u8>,
        data: &mut Vec<u8>,
        meshes: &mut [usize],
    ) -> Result<()> {
        let old_size = header.len();
        let (table, count) = self.resource_table(header)?;
        let growth = (BLOCK * meshes.len()) as i64;
        if self.resources == -1 {
            write_count(header, self.resources_pos, table)?;
            header.extend(1u32.to_le_bytes());
            header.extend(0u32.to_le_bytes());
        }
        write_count(header, table + 4, count + meshes.len())?;

        // Existing inline offsets are export-relative, and external payloads
        // are independent files. Only a shared .uexp suffix moves.
        for i in 0..count {
            let row = table + 8 + ROW * i;
            let flags = Reader::at(header, row + 40)?.u32()?;
            if flags & (AT_END | SEPARATE) == AT_END && Reader::at(header, row + 4)?.i64()? >= 0 {
                shift(header, row + 4, growth)?;
            }
        }

        // Work from the last physical export backwards; export map order
        // need not be physical order. Never move the two LOD counters apart.
        meshes.sort_unstable_by_key(|&i| std::cmp::Reverse(self.exports[i].span.end));
        for (i, &owner) in meshes.iter().enumerate() {
            let e = &self.exports[owner];
            let at = e.span.end - FOOTER;
            let index = u32::try_from(count + i).map_err(|_| "数据资源索引溢出")?;
            data.splice(at..at, render_block(index));
            header.extend(resource_row(owner, at - e.span.start));
            shift(header, e.row + 28, BLOCK as i64)?;
        }
        let new_size = header.len();
        write_count(header, self.header_size_pos, new_size)?;
        let header_delta = (new_size - old_size) as i64;
        for e in &self.exports {
            if Reader::at(header, e.row + 36)?.i64()? > 0 {
                let before = meshes
                    .iter()
                    .filter(|&&m| self.exports[m].span.end <= e.span.start)
                    .count();
                shift(header, e.row + 36, header_delta + (before * BLOCK) as i64)?;
            }
        }
        for pos in [self.bulk, self.toc] {
            if Reader::at(header, pos)?.i64()? > 0 {
                shift(header, pos, header_delta + growth)?;
            }
        }
        Ok(())
    }
}
