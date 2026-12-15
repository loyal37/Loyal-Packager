//! Legacy UE 5.4 split packages (PackageFileSummary.cpp, ObjectResource.cpp).
use super::{
    binary::Reader,
    unversioned::{Context, Walker},
    Remapper, Result,
};
use std::ops::Range;

mod mesh;
mod outline;
mod scale;

pub(super) const TAG: [u8; 4] = 0x9e2a83c1u32.to_le_bytes();
const UNVERSIONED: u32 = 0x2000;
const FILTER_EDITOR_ONLY: u32 = 0x8000_0000;
const CDO: u32 = 0x10;
const EXPORT_SIZE: usize = 96;
const SEPARATE: u32 = 0x100;
const AT_END: u32 = 1;

pub(super) struct Export {
    row: usize,
    pub name: String,
    pub class: i32,
    parent: i32,
    flags: u32,
    pub span: Range<usize>, // relative to the .uexp
}

impl Export {
    pub fn prefix(&self, r: &mut Reader) -> Result<()> {
        // UClass::SerializeDefaultObject bypasses UObject::Serialize. A plain
        // UClass (class index zero) has no script property stream at all.
        if self.flags & CDO == 0 && self.class != 0 && r.flag()? {
            let operation = r.byte()?;
            if operation != 0 {
                return Err(format!("不支持 FOverriddenPropertySet 操作 {operation}"));
            }
        }
        Ok(())
    }
}

pub(super) struct Package {
    imports: Vec<String>,
    names: Vec<String>,
    character_bones: Option<(usize, usize)>,
    pub exports: Vec<Export>,
    pub context: Context,
    header_size_pos: usize,
    bulk: usize,
    toc: usize,
    resources_pos: usize,
    resources: i32,
}

fn table(data: &[u8], (count, offset): (usize, usize), row: usize) -> Result<Reader<'_>> {
    let r = Reader::at(data, offset)?;
    if count > r.remaining() / row {
        return Err(format!("0x{offset:x} 表越界 ({count} × {row})"));
    }
    Ok(r)
}

fn object_name(r: &mut Reader, names: &[String]) -> Result<String> {
    let index = r.count()?;
    let number = r.count()?;
    let name = names
        .get(index)
        .ok_or_else(|| format!("FName 索引 {index} 越界"))?;
    Ok(if number == 0 {
        name.clone()
    } else {
        format!("{name}_{}", number - 1)
    })
}

impl Package {
    /// None means a tagged package. Never open its .uexp or assume a particular
    /// export stride before checking the actual PackageFlags.
    pub fn parse(data: &[u8]) -> Result<Option<Self>> {
        let mut r = Reader::new(data);
        if r.take(4)? != TAG {
            return Err("无效的 PACKAGE_FILE_TAG".into());
        }
        let legacy = r.i32()?;
        if legacy != -8 {
            return Err(format!("不支持的 LegacyFileVersion {legacy}，需要 UE 5.4"));
        }
        r.skip(8)?; // legacy UE3, UE4
        let ue5 = r.i32()?;
        r.skip(4)?; // licensee
        r.array(20)?; // optimized custom versions
        let header_size_pos = r.pos;
        let header_size = r.count()?;
        r.skip_string()?; // package name
        let flags = r.u32()?;
        if flags & UNVERSIONED == 0 {
            return Ok(None);
        }
        if !matches!(ue5, 0 | 1012) || header_size != data.len() {
            return Err(format!(
                "需要 UE 5.4 独立 .uasset/.uexp (UE5={ue5}, HeaderSize={header_size})"
            ));
        }
        let filtered = flags & FILTER_EDITOR_ONLY != 0;
        let names = (r.count()?, r.count()?);
        let indexed_paths = r.count()? != 0;
        r.skip(4)?;
        if !filtered {
            r.skip_string()?;
        } // LocalizationId
        r.skip(8)?; // gatherable text
        let exports = (r.count()?, r.count()?);
        let imports = (r.count()?, r.count()?);
        r.skip(20 + 16)?; // depends, soft packages, searchable names, thumbnails, GUID
        if !filtered {
            r.skip(16)?;
        } // persistent GUID
        r.array(8)?; // generations
        for _ in 0..2 {
            r.skip(10)?;
            r.skip_string()?;
        } // FEngineVersion
        r.skip(4)?;
        if r.count()? != 0 {
            return Err("不支持压缩的 Legacy 包".into());
        }
        r.skip(4)?; // package source
        for _ in 0..r.checked_count(4)? {
            r.skip_string()?;
        }
        r.skip(4)?; // registry
        let bulk = r.pos;
        r.skip(12)?; // BulkDataStartOffset + WorldTileInfoDataOffset
        r.array(4)?; // chunk IDs
        r.skip(12)?; // preload dependency table and referenced names count
        let toc = r.pos;
        r.skip(8)?;
        let resources_pos = r.pos;
        let resources = r.i32()?;

        let mut nr = table(data, names, 8)?;
        let mut strings = Vec::with_capacity(names.0);
        for _ in 0..names.0 {
            strings.push(nr.string()?);
            nr.skip(4)?; // two uint16 name hashes
        }
        let find_name = |name: &str| strings.iter().position(|s| s.eq_ignore_ascii_case(name));
        let context = Context {
            indexed_paths,
            none_name: find_name("none"),
        };
        let stride = if filtered { 32 } else { 40 };
        let mut ir = table(data, imports, stride)?;
        let mut import_names = Vec::with_capacity(imports.0);
        for _ in 0..imports.0 {
            ir.skip(20)?;
            import_names.push(object_name(&mut ir, &strings)?);
            ir.skip(stride - 28)?; // optional PackageName, then bImportOptional
        }
        let mut er = table(data, exports, EXPORT_SIZE)?;
        let mut entries = Vec::with_capacity(exports.0);
        for _ in 0..exports.0 {
            let row = er.pos;
            let class = er.i32()?;
            let parent = er.i32()?;
            er.skip(8)?;
            let name = object_name(&mut er, &strings)?;
            let flags = er.u32()?;
            let size = usize::try_from(er.i64()?).map_err(|_| "导出大小无效")?;
            let offset = usize::try_from(er.i64()?).map_err(|_| "导出偏移无效")?;
            let start = if offset == 0 && size == 0 {
                0
            } else {
                offset
                    .checked_sub(header_size)
                    .ok_or("导出起点位于包头内")?
            };
            let end = start.checked_add(size).ok_or("导出范围溢出")?;
            er.skip(EXPORT_SIZE - 44)?;
            entries.push(Export {
                row,
                name,
                class,
                parent,
                flags,
                span: start..end,
            });
        }
        Ok(Some(Self {
            imports: import_names,
            character_bones: if filtered {
                find_name("root").zip(find_name("pelvis"))
            } else {
                None
            },
            names: strings,
            exports: entries,
            context,
            header_size_pos,
            bulk,
            toc,
            resources_pos,
            resources,
        }))
    }

    pub fn native_class(&self, mut index: i32) -> Result<Option<&str>> {
        for _ in 0..=self.exports.len() {
            if index == 0 {
                return Ok(None);
            }
            if index < 0 {
                return self
                    .imports
                    .get(index.unsigned_abs() as usize - 1)
                    .map(|s| Some(s.as_str()))
                    .ok_or_else(|| format!("导入索引 {index} 越界"));
            }
            index = self
                .exports
                .get(index as usize - 1)
                .ok_or_else(|| format!("类索引 {index} 越界"))?
                .parent;
        }
        Err("生成类 SuperIndex 循环".into())
    }

    fn rewrite(
        &self,
        e: &Export,
        bytes: &[u8],
        engine: &mut Remapper,
    ) -> Result<Option<(usize, Vec<u8>)>> {
        if e.class == 0 || bytes.is_empty() {
            return Ok(None);
        }
        let native = self.native_class(e.class)?;
        // A generated class can add an unknown number of slots *before* the
        // native parent. Applying the parent schema at slot zero is unsafe.
        if e.class > 0 {
            engine.report.warnings.insert(format!(
                "{} 为生成类实例（父类 {}），已保留原始数据",
                e.name,
                native.unwrap_or("未知")
            ));
            return Ok(None);
        }
        let class = native.ok_or("缺少原生类")?;
        let key = class.to_ascii_lowercase();
        if !engine.maps.from.contains(&key) || !engine.maps.to.contains(&key) {
            engine
                .report
                .warnings
                .insert(format!("映射缺少类 {class}，已跳过该类导出"));
            return Ok(None);
        }
        if !engine.differs(&key)? {
            return Ok(None);
        }

        let mut r = Reader::new(bytes);
        e.prefix(&mut r)?;
        let mut prefix = bytes[..r.pos].to_vec();
        Walker {
            context: self.context,
            dropped: &mut engine.report.dropped,
        }
        .properties(&mut r, &mut prefix, &key, engine.maps, 0)?;
        if bytes[..r.pos] == prefix {
            return Ok(None);
        }
        Ok(Some((r.pos, prefix)))
    }

    /// Validate and build both files in memory before writing to staging.
    /// Export map order need not match physical order in the .uexp.
    pub fn remap(
        &self,
        header: &mut [u8],
        data: &[u8],
        engine: &mut Remapper,
    ) -> Result<Option<Vec<u8>>> {
        let end = data
            .len()
            .checked_sub(4)
            .filter(|&i| data[i..] == TAG)
            .ok_or(".uexp 缺少结尾 PACKAGE_FILE_TAG")?;
        let mut order: Vec<_> = (0..self.exports.len()).collect();
        order.sort_unstable_by_key(|&i| self.exports[i].span.start);
        let mut after = vec![0i64; self.exports.len()];
        let mut total = 0i64;
        let mut previous_end = 0;
        let mut copied = 0;
        let mut output = Vec::new();
        for i in order {
            let e = &self.exports[i];
            let span = &e.span;
            if span.end > end || (!span.is_empty() && span.start < previous_end) {
                return Err(format!("{} 导出范围越界或重叠 {:?}", e.name, span));
            }
            previous_end = previous_end.max(span.end);
            if total != 0 {
                shift(header, e.row + 36, total)?;
            }
            if let Some((old, new)) =
                self.rewrite(e, &data[span.clone()], engine)
                    .map_err(|err| {
                        format!(
                            "导出 {} ({})：{err}",
                            e.name,
                            self.native_class(e.class).ok().flatten().unwrap_or("?")
                        )
                    })?
            {
                output.extend_from_slice(&data[copied..span.start]);
                output.extend_from_slice(&new);
                copied = span.start + old;
                let delta = new.len() as i64 - old as i64;
                shift(header, e.row + 28, delta)?;
                total += delta;
                engine.report.exports += 1;
            }
            after[i] = total;
        }
        if copied == 0 {
            return Ok(None);
        }
        output.extend_from_slice(&data[copied..]);
        if !output.ends_with(&TAG) || output.len() as i64 != data.len() as i64 + total {
            return Err("重建 .uexp 长度或结尾错误".into());
        }
        if total != 0 {
            for pos in [self.bulk, self.toc] {
                if Reader::at(header, pos)?.i64()? > 0 {
                    shift(header, pos, total)?;
                }
            }
        }
        // Per-owner shifts can be nonzero even if the net change cancels.
        if self.resources > 0 && (total != 0 || after.iter().any(|&n| n != 0)) {
            self.fix_resources(header, &after, total)?;
        }
        Ok(Some(output))
    }

    fn fix_resources(&self, header: &mut [u8], after: &[i64], total: i64) -> Result<()> {
        let mut r = Reader::at(header, self.resources as usize)?;
        if r.u32()? != 1 {
            return Err("不支持的 FObjectDataResource 版本".into());
        }
        let count = r.checked_count(44)?;
        let start = r.pos;
        for i in 0..count {
            let row = start + 44 * i;
            let mut resource = Reader::at(header, row + 4)?;
            let offset = resource.i64()?;
            resource.skip(24)?; // duplicate offset, serial size, raw size
            let outer = resource.i32()?;
            let flags = resource.u32()?;
            if flags & SEPARATE != 0 || offset < 0 {
                continue;
            }
            let delta = if flags & AT_END != 0 {
                total
            } else if outer > 0 {
                // FExportProxyArchive::Tell is relative to the owning export.
                // Changes to earlier exports move the owner, not this offset.
                let owner = self
                    .exports
                    .get(outer as usize - 1)
                    .ok_or_else(|| format!("资源 {i} 的 OuterIndex 无效"))?;
                Reader::at(header, owner.row + 28)?.i64()? - owner.span.len() as i64
            } else {
                let pos = offset as usize;
                let locate = |p: usize| self.exports.iter().position(|e| e.span.contains(&p));
                let owner = locate(pos)
                    .or_else(|| pos.checked_sub(header.len()).and_then(locate))
                    .ok_or_else(|| format!("无法确定内联资源 {i} 所属导出"))?;
                after[owner]
            };
            shift(header, row + 4, delta)?;
        }
        Ok(())
    }
}

fn shift(data: &mut [u8], pos: usize, delta: i64) -> Result<()> {
    let value = Reader::at(data, pos)?
        .i64()?
        .checked_add(delta)
        .filter(|v| *v >= 0)
        .ok_or("包偏移修正溢出")?;
    data[pos..pos + 8].copy_from_slice(&value.to_le_bytes());
    Ok(())
}
