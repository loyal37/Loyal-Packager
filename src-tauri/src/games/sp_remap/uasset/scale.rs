//! Normalize the UE 5.4 FBX unit conversion in a cooked mesh's reference pose.
//! Only the staging copy changes. The mesh is already in centimeters.
use super::{
    super::{Drops, Mapping, Schema},
    Export, Package, Reader, Remapper, Result, Walker,
};
use std::ops::Range;

const TRANSFORM: usize = 80; // FQuat4d, translation and scale (two FVector3d)
const TRANSLATION: Range<usize> = 32..56;
const SCALE: Range<usize> = 56..80;

impl Package {
    pub(super) fn normalize_roots(
        &self,
        data: &mut [u8],
        meshes: &[usize],
        engine: &mut Remapper,
        ready: bool,
    ) -> Result<usize> {
        let Some(bones) = self.character_bones else {
            return Ok(0);
        };
        let schema = if ready {
            engine.maps.to
        } else {
            engine.maps.from
        };
        if !schema.contains("skeletalmesh") {
            return Ok(0);
        }
        let mut changed = 0;
        for &owner in meshes {
            let e = &self.exports[owner];
            let bytes = &mut data[e.span.clone()]; // checked by mesh_ready
            let poses = match pose_range(e, bytes, self, schema, bones) {
                Ok(Some(range)) => range,
                Ok(None) => continue,
                // An already converted package may use a different SP mapping.
                // Leave its opaque export alone, as earlier builds did.
                Err(err) if ready => {
                    engine.report.warnings.insert(format!(
                        "{} 已转换，无法确认参考骨架布局，保留原缩放（{err}）",
                        e.name
                    ));
                    continue;
                }
                Err(err) => return Err(format!("{} 参考骨架：{err}", e.name)),
            };
            if normalize(&mut bytes[poses]).map_err(|err| format!("{} 参考姿势：{err}", e.name))?
            {
                changed += 1;
            }
        }
        Ok(changed)
    }
}

// Follow the actual property stream and native fields. Neither material count
// nor the serialized size of an individual FSkeletalMaterial is fixed.
fn pose_range(
    export: &Export,
    bytes: &[u8],
    pkg: &Package,
    schema: &Schema,
    (root, pelvis): (usize, usize),
) -> Result<Option<Range<usize>>> {
    let mut r = Reader::new(bytes);
    export.prefix(&mut r)?;
    Walker {
        context: pkg.context,
        dropped: &mut Drops::new(),
    }
    .properties(
        &mut r,
        &mut Vec::new(),
        "skeletalmesh",
        Mapping {
            from: schema,
            to: schema,
        },
        0,
    )?;
    if r.flag()? {
        r.skip(16)?; // UObject GUID
    }
    if r.take(2)? != [5, 0] {
        return Ok(None); // require the cooked, editor-stripped layout
    }
    r.skip(7 * 8)?; // imported bounds
    for _ in 0..r.checked_count(40)? {
        r.skip(4 + 8)?; // MaterialInterface, MaterialSlotName
        if r.flag()? {
            r.skip(8)?; // ImportedMaterialSlotName
        }
        r.flag()?;
        r.flag()?;
        r.skip(4 * 4)?; // UV channel densities
    }

    let count = r.checked_count(12)?;
    if count < 2 {
        return Ok(None);
    }
    let info = r.take(count * 12)?;
    // Limit the automatic conversion to SP character rigs. A prop or other
    // custom mesh can use an intentional 100x root scale.
    let mut has_pelvis = false;
    for (i, row) in info.chunks_exact(12).enumerate() {
        let mut bone = Reader::new(row);
        let name = (bone.count()?, bone.count()?);
        let parent = bone.i32()?;
        if i == 0 && name != (root, 0) {
            return Ok(None);
        }
        if (i == 0 && parent != -1) || (i > 0 && parent as usize >= i) {
            return Err(format!("骨骼 {i} 的父索引 {parent} 无效"));
        }
        has_pelvis |= parent == 0 && name == (pelvis, 0);
    }
    if !has_pelvis {
        return Ok(None);
    }
    if r.checked_count(TRANSFORM)? != count {
        return Err("骨骼数与参考姿势数不一致".into());
    }
    let start = r.pos;
    let transforms = r.take(count * TRANSFORM)?;
    let factor = number(&transforms[56..64]);
    if (factor - 100.0).abs() > 0.0001
        || !transforms[SCALE]
            .chunks_exact(8)
            .all(|s| number(s) == factor)
    {
        return Ok(None);
    }
    let poses = start..r.pos;

    // RawNameToIndexMap independently confirms the end of the transform
    // array. Its serialized iteration order may differ from the bone order.
    if r.checked_count(12)? != count {
        return Err("骨骼名称映射数量不匹配".into());
    }
    let mut seen = vec![false; count];
    for _ in 0..count {
        let name = r.take(8)?;
        let i = r.count()?;
        if i >= count || seen[i] || name != &info[i * 12..i * 12 + 8] {
            return Err("骨骼名称映射与骨骼表不一致".into());
        }
        seen[i] = true;
    }
    Ok(Some(poses))
}

fn number(bytes: &[u8]) -> f64 {
    f64::from_le_bytes(bytes.try_into().unwrap())
}

fn normalize(poses: &mut [u8]) -> Result<bool> {
    let factor = number(&poses[56..64]);
    // Check every transform before changing any bytes. Preserve authored
    // hierarchies with additional scale factors on descendants.
    for (i, pose) in poses.chunks_exact(TRANSFORM).enumerate() {
        if !pose.chunks_exact(8).all(|x| number(x).is_finite()) {
            return Err(format!("骨骼 {i} 的变换包含非有限数值"));
        }
        if i > 0 {
            if pose[SCALE]
                .chunks_exact(8)
                .any(|x| (number(x) - 1.0).abs() > 0.0001)
            {
                return Ok(false);
            }
            if pose[TRANSLATION]
                .chunks_exact(8)
                .any(|x| !(number(x) * factor).is_finite())
            {
                return Err(format!("骨骼 {i} 的平移溢出"));
            }
        }
    }
    // Every descendant inherits the original uniform root scale. Converting
    // each local offset once keeps all component-space joint positions fixed.
    let (root, children) = poses.split_at_mut(TRANSFORM);
    for s in root[SCALE].chunks_exact_mut(8) {
        s.copy_from_slice(&1.0f64.to_le_bytes());
    }
    for pose in children.chunks_exact_mut(TRANSFORM) {
        for t in pose[TRANSLATION].chunks_exact_mut(8) {
            t.copy_from_slice(&(number(t) * factor).to_le_bytes());
        }
    }
    Ok(true)
}
