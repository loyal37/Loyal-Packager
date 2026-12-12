//! Uncompressed .usmap v3 (large enums) and v4 (explicit enum values).
use super::{binary::Reader, native_structs, Result};
use std::cell::OnceCell;
use std::collections::{HashMap, HashSet};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Kind {
    Byte,
    Bool,
    Int,
    Float,
    Object,
    Name,
    Delegate,
    Double,
    Array(Box<Kind>),
    Struct(String),
    Str,
    Text,
    Interface,
    Multicast,
    WeakObject,
    LazyObject,
    AssetObject,
    SoftObject,
    UInt64,
    UInt32,
    UInt16,
    Int64,
    Int16,
    Int8,
    Map(Box<Kind>, Box<Kind>),
    Set(Box<Kind>),
    Enum(Box<Kind>, String),
    FieldPath,
    Optional(Box<Kind>),
    Utf8Str,
    AnsiStr,
    Unknown,
}

fn name(names: &[String], index: u32) -> Result<&str> {
    names
        .get(index as usize)
        .map(String::as_str)
        .ok_or_else(|| format!("usmap 名称索引越界 {index}"))
}

impl Kind {
    fn read(r: &mut Reader, names: &[String], depth: u8) -> Result<Self> {
        if depth > 32 {
            return Err("usmap 属性类型嵌套过深".into());
        }
        let inner = |r: &mut Reader| Self::read(r, names, depth + 1).map(Box::new);
        Ok(match r.byte()? {
            0 => Self::Byte,
            1 => Self::Bool,
            2 => Self::Int,
            3 => Self::Float,
            4 => Self::Object,
            5 => Self::Name,
            6 => Self::Delegate,
            7 => Self::Double,
            8 => Self::Array(inner(r)?),
            9 => Self::Struct(name(names, r.u32()?)?.to_ascii_lowercase()),
            10 => Self::Str,
            11 => Self::Text,
            12 => Self::Interface,
            13 => Self::Multicast,
            14 => Self::WeakObject,
            15 => Self::LazyObject,
            16 => Self::AssetObject,
            17 => Self::SoftObject,
            18 => Self::UInt64,
            19 => Self::UInt32,
            20 => Self::UInt16,
            21 => Self::Int64,
            22 => Self::Int16,
            23 => Self::Int8,
            24 => Self::Map(inner(r)?, inner(r)?),
            25 => Self::Set(inner(r)?),
            26 => Self::Enum(inner(r)?, name(names, r.u32()?)?.to_ascii_lowercase()),
            27 => Self::FieldPath,
            28 => Self::Optional(inner(r)?),
            29 => Self::Utf8Str,
            30 => Self::AnsiStr,
            255 => Self::Unknown,
            id => return Err(format!("不支持的 usmap 属性类型 {id}")),
        })
    }

    fn dependencies<'a>(&'a self, pending: &mut Vec<&'a str>) {
        match self {
            Self::Struct(key) => {
                if let Some(child) = native_structs::dependency(key) {
                    pending.push(child);
                }
            }
            Self::Map(k, v) => {
                k.dependencies(pending);
                v.dependencies(pending);
            }
            Self::Array(t) | Self::Set(t) | Self::Optional(t) => t.dependencies(pending),
            _ => {}
        }
    }
}

struct Property {
    index: usize,
    dim: u8,
    name: String,
    kind: Kind,
}

struct Definition {
    parent: Option<String>,
    count: usize,
    properties: Vec<Property>,
    layout: OnceCell<Layout>,
}

pub(super) struct Slot {
    pub name: String,
    pub kind: Kind,
    pub element: u8,
    dim: u8,
}

pub(super) struct Layout {
    // Non-serialized entries still take up their schema indices.
    slots: Vec<Option<Slot>>,
    by_name: HashMap<(String, u8), usize>,
}

impl Layout {
    pub fn slot(&self, index: usize) -> Result<&Slot> {
        self.slots
            .get(index)
            .and_then(Option::as_ref)
            .ok_or_else(|| format!("属性槽 {index} 不存在（共 {} 槽）", self.slots.len()))
    }

    pub fn index(&self, name: &str, element: u8) -> Option<usize> {
        self.by_name
            .get(&(name.to_ascii_lowercase(), element))
            .copied()
    }

    fn matches(&self, other: &Self) -> bool {
        self.slots.len() == other.slots.len()
            && self
                .slots
                .iter()
                .zip(&other.slots)
                .all(|(a, b)| match (a, b) {
                    (Some(a), Some(b)) => {
                        a.name.eq_ignore_ascii_case(&b.name)
                            && a.dim == b.dim
                            && a.element == b.element
                            && a.kind == b.kind
                    }
                    (None, None) => true,
                    _ => false,
                })
    }
}

pub(super) struct Schema {
    defs: HashMap<String, Definition>,
    ambiguous: HashSet<String>,
    pub enums: HashMap<String, Vec<(i64, String)>>,
}

impl Schema {
    pub fn parse(data: &[u8]) -> Result<Self> {
        let mut r = Reader::new(data);
        if r.u16()? != 0x30c4 {
            return Err("usmap 文件签名错误".into());
        }
        let version = r.byte()?;
        if !matches!(version, 3 | 4) {
            return Err(format!("不支持 usmap v{version}，需要 v3/v4"));
        }
        if r.flag()? {
            r.skip(8)?; // UE4 + UE5
            r.array(20)?; // GUID + custom version
            r.skip(4)?; // NetCL
        }
        let compression = r.byte()?;
        if compression != 0 {
            return Err(format!(
                "不支持压缩 usmap (compression={compression})，请使用未压缩映射"
            ));
        }
        let packed = r.u32()?;
        let unpacked = r.u32()?;
        if packed != unpacked || packed as usize != r.remaining() {
            return Err("usmap 文件大小与头部不符".into());
        }
        let mut names = Vec::new();
        for _ in 0..r.checked_count(2)? {
            let len = r.u16()? as usize;
            let s = std::str::from_utf8(r.take(len)?).map_err(|e| e.to_string())?;
            names.push(s.to_owned());
        }
        let mut enums = HashMap::new();
        for _ in 0..r.checked_count(6)? {
            let key = name(&names, r.u32()?)?.to_ascii_lowercase();
            let mut values = Vec::new();
            for i in 0..r.u16()? {
                let value = if version == 4 { r.i64()? } else { i64::from(i) };
                values.push((value, name(&names, r.u32()?)?.to_owned()));
            }
            enums.insert(key, values);
        }
        let mut defs = HashMap::new();
        let mut ambiguous = HashSet::new();
        for _ in 0..r.checked_count(12)? {
            let key = name(&names, r.u32()?)?.to_ascii_lowercase();
            let parent = match r.u32()? {
                u32::MAX => None,
                id => Some(name(&names, id)?.to_ascii_lowercase()),
            };
            let count = r.u16()? as usize;
            let mut properties = Vec::new();
            for _ in 0..r.u16()? {
                let index = r.u16()? as usize;
                let dim = r.byte()?;
                if dim == 0 || index + dim as usize > count {
                    return Err(format!("{key} 静态数组维度无效"));
                }
                let name = name(&names, r.u32()?)?.to_owned();
                let kind = Kind::read(&mut r, &names, 0)?;
                properties.push(Property {
                    index,
                    dim,
                    name,
                    kind,
                });
            }
            let def = Definition {
                parent,
                count,
                properties,
                layout: OnceCell::new(),
            };
            if defs.insert(key.clone(), def).is_some() {
                ambiguous.insert(key);
            }
        }
        Ok(Self {
            defs,
            ambiguous,
            enums,
        })
    }

    pub fn contains(&self, key: &str) -> bool {
        self.defs.contains_key(key)
    }

    // Keys are folded once, at the package/import and usmap boundaries.
    pub fn layout(&self, key: &str) -> Result<&Layout> {
        let get = |k: &str| {
            if self.ambiguous.contains(k) {
                return Err(format!("usmap 中存在同名类型 {k}"));
            }
            self.defs
                .get(k)
                .ok_or_else(|| format!("usmap 缺少类型 {k}"))
        };
        let root = get(key)?;
        if let Some(layout) = root.layout.get() {
            return Ok(layout);
        }
        let mut slots = Vec::new();
        let mut by_name = HashMap::new();
        let mut chain = HashSet::new();
        let mut next = Some(key);
        while let Some(k) = next {
            if !chain.insert(k) {
                return Err(format!("{key} 的父类链存在循环"));
            }
            let def = get(k)?;
            let base = slots.len();
            if base + def.count > 1_000_000 {
                return Err(format!("{key} 属性表过大"));
            }
            slots.resize_with(base + def.count, || None);
            for p in &def.properties {
                for element in 0..p.dim {
                    let index = base + p.index + element as usize;
                    if slots[index].is_some()
                        || by_name
                            .insert((p.name.to_ascii_lowercase(), element), index)
                            .is_some()
                    {
                        return Err(format!("{k}.{} 属性重复", p.name));
                    }
                    slots[index] = Some(Slot {
                        name: p.name.clone(),
                        kind: p.kind.clone(),
                        dim: p.dim,
                        element,
                    });
                }
            }
            next = def.parent.as_deref();
        }
        Ok(root.layout.get_or_init(|| Layout { slots, by_name }))
    }

    // A per-root graph walk handles recursive container types without caching
    // incomplete results for a cycle. The caller caches completed root checks.
    pub fn differs(&self, other: &Self, key: &str) -> Result<bool> {
        let mut pending = vec![key];
        let mut seen = HashSet::new();
        while let Some(k) = pending.pop() {
            if !seen.insert(k) {
                continue;
            }
            if !self.contains(k) || !other.contains(k) {
                return Ok(true);
            }
            let a = self.layout(k)?;
            let b = other.layout(k)?;
            if !a.matches(b) {
                return Ok(true);
            }
            for slot in a.slots.iter().flatten() {
                slot.kind.dependencies(&mut pending);
            }
        }
        Ok(false)
    }
}
