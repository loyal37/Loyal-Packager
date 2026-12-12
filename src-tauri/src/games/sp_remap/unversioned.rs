//! Walk only the reflected prefix of an export. All leaf bytes, including
//! floats, string encodings, package indices and enum values, stay verbatim.
use super::{
    binary::Reader,
    header::{self, Field},
    native_structs::{self, Layout},
    usmap::{Kind, Schema},
    Result,
};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Default)]
pub(super) struct Context {
    pub indexed_paths: bool,
    pub none_name: Option<usize>,
}

#[derive(Clone, Copy)]
pub(super) struct Mapping<'a> {
    pub from: &'a Schema,
    pub to: &'a Schema,
}

pub(super) type Drops = BTreeMap<String, usize>;

pub(super) struct Walker<'a> {
    pub context: Context,
    pub dropped: &'a mut Drops,
}

const MAX_DEPTH: usize = 64;

fn check_depth(depth: usize) -> Result<()> {
    if depth > MAX_DEPTH {
        return Err("UPS 属性嵌套过深".into());
    }
    Ok(())
}

impl Walker<'_> {
    pub fn properties(
        &mut self,
        r: &mut Reader,
        out: &mut Vec<u8>,
        key: &str,
        maps: Mapping,
        depth: usize,
    ) -> Result<()> {
        check_depth(depth)?;
        let start = r.pos;
        let fields = header::decode(r)?;
        let header_end = r.pos;
        if fields.is_empty() {
            out.extend_from_slice(&r.data[start..header_end]);
            return Ok(());
        }
        let source = maps.from.layout(key)?;
        let target = maps.to.layout(key)?;
        // Values are read in source order. Keep ranges into a single buffer so
        // target reordering never loses the association between a field and its data.
        let mut body = Vec::new();
        let mut entries = Vec::with_capacity(fields.len());
        let mut changed = false;
        for f in fields {
            let prop = source.slot(f.slot)?;
            let index = target.index(&prop.name, prop.element);
            let at = body.len();
            let location = r.pos;
            let err = |reason: String| {
                format!(
                    "{key}.{}[槽 {} @ 0x{location:x}]：{reason}",
                    prop.name, f.slot
                )
            };
            if let Some(slot) = index {
                let to = target.slot(slot)?;
                if prop.kind != to.kind {
                    // UE 5.4.1 SP widened FMaterialShadingModelField's bitset.
                    if key == "materialshadingmodelfield"
                        && prop.kind == Kind::UInt16
                        && to.kind == Kind::UInt32
                    {
                        if !f.zero {
                            body.extend(u32::from(r.u16().map_err(err)?).to_le_bytes());
                        }
                    } else {
                        return Err(err(format!(
                            "属性类型不兼容 {:?} → {:?}",
                            prop.kind, to.kind
                        )));
                    }
                } else if !f.zero {
                    self.value(r, &mut body, &prop.kind, maps, depth + 1)
                        .map_err(err)?;
                }
                changed |= slot != f.slot;
                entries.push((Field { slot, zero: f.zero }, at..body.len()));
            } else {
                // A removed nested struct need not exist anywhere in the target.
                if !f.zero {
                    let source_only = Mapping {
                        from: maps.from,
                        to: maps.from,
                    };
                    self.value(r, &mut body, &prop.kind, source_only, depth + 1)
                        .map_err(err)?;
                    body.truncate(at);
                }
                *self
                    .dropped
                    .entry(format!("{key}.{}", prop.name))
                    .or_default() += 1;
                changed = true;
            }
        }
        if !changed {
            out.extend_from_slice(&r.data[start..header_end]);
            out.extend(body);
        } else {
            entries.sort_unstable_by_key(|(f, _)| f.slot);
            let fields: Vec<_> = entries.iter().map(|(f, _)| *f).collect();
            header::encode(&fields, out);
            for (_, range) in entries {
                out.extend_from_slice(&body[range]);
            }
        }
        Ok(())
    }

    fn items(
        &mut self,
        r: &mut Reader,
        out: &mut Vec<u8>,
        key: &Kind,
        value: Option<&Kind>,
        maps: Mapping,
        depth: usize,
    ) -> Result<()> {
        let start = r.pos;
        if value.is_none() {
            if let Some(width) = fixed_size(key) {
                if width == 0 {
                    r.count()?;
                } else {
                    r.array(width)?;
                }
                out.extend_from_slice(&r.data[start..r.pos]);
                return Ok(());
            }
        }
        let count = r.checked_count(1)?;
        out.extend_from_slice(&r.data[start..r.pos]);
        for _ in 0..count {
            self.value(r, out, key, maps, depth + 1)?;
            if let Some(v) = value {
                self.value(r, out, v, maps, depth + 1)?;
            }
        }
        Ok(())
    }

    pub fn value(
        &mut self,
        r: &mut Reader,
        out: &mut Vec<u8>,
        kind: &Kind,
        maps: Mapping,
        depth: usize,
    ) -> Result<()> {
        check_depth(depth)?;
        use Kind::*;
        let start = r.pos;
        match kind {
            Array(t) => return self.items(r, out, t, None, maps, depth),
            Set(t) => {
                self.items(r, out, t, None, maps, depth)?; // removed elements
                return self.items(r, out, t, None, maps, depth);
            }
            Map(k, v) => {
                self.items(r, out, k, None, maps, depth)?; // removed keys
                return self.items(r, out, k, Some(v), maps, depth);
            }
            Optional(t) => {
                // FOptionalProperty uses FBinaryArchiveFormatter::TryEnterField.
                // Its archive bool is uint32, unlike an FBoolProperty.
                let set = r.flag()?;
                out.extend_from_slice(&r.data[start..r.pos]);
                if set {
                    self.value(r, out, t, maps, depth + 1)?;
                }
                return Ok(());
            }
            Struct(key) => return self.structure(r, out, key, maps, depth + 1),
            Enum(t, _) => return self.value(r, out, t, maps, depth + 1),
            Str => r.skip_string()?,
            AnsiStr | Utf8Str => r.array(1)?,
            Text => self.text(r, depth + 1)?,
            SoftObject | AssetObject => native_structs::soft_path(r, self.context.indexed_paths)?,
            FieldPath => {
                r.array(8)?;
                r.skip(4)?;
            }
            Multicast => r.array(12)?, // both sparse and inline store a delegate list
            Bool => {
                if r.byte()? > 1 {
                    return Err("布尔属性不是 0 或 1".into());
                }
            }
            _ => r.skip(fixed_size(kind).ok_or_else(|| format!("未知属性类型 {kind:?}"))?)?,
        }
        out.extend_from_slice(&r.data[start..r.pos]);
        Ok(())
    }

    fn structure(
        &mut self,
        r: &mut Reader,
        out: &mut Vec<u8>,
        key: &str,
        maps: Mapping,
        depth: usize,
    ) -> Result<()> {
        check_depth(depth)?;
        let start = r.pos;
        match native_structs::layout(key) {
            Layout::Reflected => return self.properties(r, out, key, maps, depth),
            Layout::Nanite => {
                if r.flag()? {
                    r.skip(4)?;
                }
                out.extend_from_slice(&r.data[start..r.pos]);
                return self.properties(r, out, key, maps, depth);
            }
            Layout::Niagara => {
                // FNiagaraTypeDefinitionHandle serializes the definition itself.
                out.extend_from_slice(r.take(8)?);
                self.properties(r, out, "niagaratypedefinition", maps, depth)?;
                let tail = r.pos;
                match key {
                    "niagaravariable" => r.array(1)?,
                    "niagaravariablewithoffset" => r.skip(4)?,
                    _ => {}
                }
                out.extend_from_slice(&r.data[tail..r.pos]);
                return Ok(());
            }
            Layout::Inline => {
                let path = r.string()?;
                out.extend_from_slice(&r.data[start..r.pos]);
                if !path.is_empty() {
                    let name = path.rsplit('.').next().unwrap().to_ascii_lowercase();
                    self.structure(r, out, &name, maps, depth + 1)?;
                }
                return Ok(());
            }
            layout @ (Layout::Segment | Layout::SubSequenceTree) => {
                let tree = matches!(layout, Layout::SubSequenceTree);
                let child = if tree {
                    native_structs::tree_prefix(r)?;
                    "moviescenewarpcounter"
                } else {
                    r.skip(18)?; // frame range, ID, bAllowEmpty
                    "sectionevaluationdata"
                };
                let count = r.checked_count(2)?;
                out.extend_from_slice(&r.data[start..r.pos]);
                for _ in 0..count {
                    if tree {
                        out.extend_from_slice(r.take(5)?);
                    }
                    self.properties(r, out, child, maps, depth + 1)?;
                }
                return Ok(());
            }
            layout => native_structs::skip(r, layout, self.context.indexed_paths)?,
        }
        out.extend_from_slice(&r.data[start..r.pos]);
        Ok(())
    }

    // Text.cpp and TextHistory.cpp, current UE 5.4 cooked versions.
    fn text(&self, r: &mut Reader, depth: usize) -> Result<()> {
        check_depth(depth)?;
        r.skip(4)?; // flags
        let history = r.byte()? as i8;
        match history {
            -1 => {
                if r.flag()? {
                    r.skip_string()?;
                }
            }
            0 => {
                for _ in 0..3 {
                    r.skip_string()?;
                }
            }
            1..=3 => {
                self.text(r, depth + 1)?;
                for _ in 0..r.checked_count(1)? {
                    if history != 2 {
                        r.skip_string()?;
                    }
                    self.argument(r, history == 3, depth)?;
                }
            }
            4..=6 => {
                if history == 6 {
                    r.skip_string()?;
                } // currency code
                self.argument(r, false, depth)?;
                if r.flag()? {
                    r.skip(25)?;
                } // two bools, rounding, four int32 limits
                r.skip_string()?;
            }
            7..=9 => {
                r.skip(8)?;
                let style = r.byte()?;
                if history == 9 {
                    r.skip(1)?;
                    if style == 5 {
                        r.skip_string()?;
                    }
                }
                r.skip_string()?; // time zone
                r.skip_string()?; // culture
            }
            10 => {
                self.text(r, depth + 1)?;
                r.skip(1)?;
            }
            11 => {
                r.skip(8)?;
                r.skip_string()?;
            }
            12 => {
                let id = r.count()?;
                let number = r.i32()?;
                if Some(id) != self.context.none_name || number != 0 {
                    r.array(1)?;
                }
            }
            t => return Err(format!("未知 FText 历史类型 {t}")),
        }
        Ok(())
    }

    fn argument(&self, r: &mut Reader, data: bool, depth: usize) -> Result<()> {
        match r.byte()? {
            1 if data => Ok(()), // FFormatArgumentData has no UInt variant payload
            5 if data => r.skip(1),
            0 | 1 | 3 | 5 => r.skip(8),
            2 => r.skip(4),
            4 => self.text(r, depth + 1),
            t => Err(format!("未知 FText 参数类型 {t}")),
        }
    }
}

fn fixed_size(kind: &Kind) -> Option<usize> {
    use Kind::*;
    Some(match kind {
        Byte | Int8 | Bool => 1,
        UInt16 | Int16 => 2,
        Int | UInt32 | Float | Object | WeakObject | Interface => 4,
        Double | Name | UInt64 | Int64 => 8,
        Delegate => 12,
        LazyObject => 16,
        Enum(t, _) => return fixed_size(t),
        Struct(key) => match native_structs::layout(key) {
            Layout::Fixed(n) => n,
            _ => return None,
        },
        _ => return None,
    })
}
