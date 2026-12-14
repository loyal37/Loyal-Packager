//! retoc verify checks the container, not the package layout. Read back only
//! the meshes touched by this build and check the conversion before publish.
use super::{binary::Reader, uasset::Package, Result};
use crate::{
    models::BuildOutcome,
    pipeline::runner::{self, Cancellation, TextEncoding},
};
use std::{
    fs,
    ops::Range,
    path::{Path, PathBuf},
};

#[derive(Default, Debug)]
pub struct MeshChecks(Vec<Expected>);

#[derive(Debug)]
struct Expected {
    path: String,
    uexp: PathBuf,
    cooked_size: usize,
    bulk_map: Vec<u8>,
    exports: Vec<Range<usize>>,
}

impl MeshChecks {
    pub(super) fn track(&mut self, path: &Path, header: &[u8], uexp: &Path) -> Result<()> {
        let pkg = Package::parse(header)?.ok_or("骨骼网格缺少已转换的包头")?;
        let (table, count) = pkg.resource_table(header)?;
        if count == 0 {
            return Err("转换后的网格没有数据资源表".into());
        }
        let mut bulk_map = Vec::with_capacity(count * 32);
        for row in header[table + 8..].chunks_exact(44) {
            // FObjectDataResource -> FBulkDataMapEntry (no raw size or owner).
            bulk_map.extend_from_slice(&row[4..28]);
            bulk_map.extend_from_slice(&row[40..44]);
            bulk_map.extend_from_slice(&[0; 4]);
        }
        self.0.push(Expected {
            path: path.to_string_lossy().replace('\\', "/"),
            uexp: uexp.to_owned(),
            cooked_size: header.len(),
            bulk_map,
            exports: pkg.exports.into_iter().map(|e| e.span).collect(),
        });
        Ok(())
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub(crate) fn verify(
        &self,
        retoc: &Path,
        utoc: &Path,
        list: &[String],
        cancel: &Cancellation,
    ) -> BuildOutcome<usize> {
        let tmp = utoc.with_extension("mesh-check");
        for expected in &self.0 {
            cancel.check()?;
            let id = chunk_id(list, &expected.path)?;
            runner::run(
                retoc,
                &[
                    "get".as_ref(),
                    utoc.as_os_str(),
                    id.as_ref(),
                    tmp.as_os_str(),
                ],
                TextEncoding::Utf8,
                cancel,
                |_, _| {},
            )?
            .ensure_success("无法回读骨骼网格")?;
            let bytes = fs::read(&tmp)?;
            fs::remove_file(&tmp)?;
            expected
                .check(&bytes, &fs::read(&expected.uexp)?)
                .map_err(|e| format!("{}：{e}", expected.path))?;
        }
        Ok(self.0.len())
    }
}

fn chunk_id<'a>(list: &'a [String], path: &str) -> Result<&'a str> {
    let mut ids = list.iter().filter_map(|line| {
        let (prefix, listed) = line.split_once(" ExportBundleData ")?;
        let id = prefix.split_whitespace().next_back()?;
        let listed = listed.trim().replace('\\', "/");
        (id.len() == 24
            && id.bytes().all(|b| b.is_ascii_hexdigit())
            && listed.trim_start_matches("../").eq_ignore_ascii_case(path))
        .then_some(id)
    });
    match (ids.next(), ids.next()) {
        (Some(id), None) => Ok(id),
        _ => Err(format!("无法从容器索引唯一定位骨骼网格 {path}")),
    }
}

impl Expected {
    fn check(&self, bytes: &[u8], uexp: &[u8]) -> Result<()> {
        // UE5.4 FZenPackageSummary. The bulk map ends exactly where
        // ImportedPublicExportHashes starts, after the aligned name batch.
        let mut summary = Reader::new(bytes);
        summary.skip(4)?;
        let size = summary.count()?;
        let header = bytes.get(..size).ok_or("Zen 包头长度越界")?;
        summary.skip(12)?;
        if summary.count()? != self.cooked_size || bytes[size..] != *uexp {
            return Err("Zen 包头或导出内容与暂存数据不符".into());
        }
        let hashes = summary.count()?;
        let map = hashes
            .checked_sub(self.bulk_map.len() + 8)
            .ok_or("BulkDataMap 起点无效")?;
        let mut r = Reader::at(header, map)?;
        if r.i64()? != self.bulk_map.len() as i64 || r.take(self.bulk_map.len())? != self.bulk_map {
            return Err("Zen BulkDataMap 与暂存资源表不符".into());
        }
        summary.skip(4)?;
        let mut exports = Reader::at(header, summary.count()?)?;
        let export_end = summary.count()?;
        for span in &self.exports {
            if exports.i64()? != span.start as i64 || exports.i64()? != span.len() as i64 {
                return Err("Zen 导出位置或长度不符".into());
            }
            exports.skip(56)?; // remaining fields of the 72-byte FExportMapEntry
        }
        if exports.pos != export_end {
            return Err("Zen 导出表长度不符".into());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lookup_requires_a_unique_export_path_including_spaces() {
        let line = "Mod P 6bc140ed9e3c02dd00000001 ExportBundleData    ../../../SilverPalace/Content/a b.uasset".to_owned();
        let path = "SilverPalace/Content/a b.uasset";
        assert_eq!(
            chunk_id(std::slice::from_ref(&line), path).unwrap(),
            "6bc140ed9e3c02dd00000001"
        );
        assert!(chunk_id(&[], path).is_err());
        assert!(chunk_id(&[line.clone(), line], path).is_err());
    }

    #[test]
    fn rejects_broken_zen_map_export_and_payload() {
        let expected = Expected {
            path: String::new(),
            uexp: PathBuf::new(),
            cooked_size: 320,
            bulk_map: vec![0; 32],
            exports: vec![0..2, 2..6],
        };
        let mut data = vec![0u8; 272 + 6];
        for (pos, n) in [
            (4, 272u32),
            (20, 320),
            (24, 128),
            (32, 128),
            (36, 272),
            (88, 32),
            (136, 2),
            (200, 2),
            (208, 4),
        ] {
            data[pos..pos + 4].copy_from_slice(&n.to_le_bytes());
        }
        expected.check(&data, &[0; 6]).unwrap();
        for pos in [4, 20, 24, 32, 36, 88, 96, 128, 136, 200, 208, 272] {
            data[pos] ^= 1;
            assert!(expected.check(&data, &[0; 6]).is_err());
            data[pos] ^= 1;
        }
    }
}
