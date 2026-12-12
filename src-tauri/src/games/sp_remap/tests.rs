use super::*;
use binary::Reader;
use header::Field;
use std::path::PathBuf;
use uasset::{Export, Package, TAG};
use unversioned::{Context, Walker};
use usmap::Kind;

fn real_maps() -> Option<SpMaps> {
    let dir = std::env::var_os("LOYAL_SP_MAPS").map(PathBuf::from);
    let roots = dir.into_iter().chain([
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../tools/sp"),
        PathBuf::from(r"E:\Loyal Packager\tools\sp"),
    ]);
    roots
        .map(|root| SpMaps {
            vanilla: root.join("vanilla_ue54.usmap"),
            silver_palace: root.join("SilverPalace.usmap"),
        })
        .find(|p| p.vanilla.is_file() && p.silver_palace.is_file())
}

#[test]
fn real_schemas_if_available() {
    let Some(paths) = real_maps() else {
        eprintln!("Skipped real schemas (set LOYAL_SP_MAPS)");
        return;
    };
    let a = load(&paths.vanilla).unwrap();
    let b = load(&paths.silver_palace).unwrap();
    assert_eq!((a.enums.len(), b.enums.len()), (2067, 3352));
    for (class, name, from, to) in [
        ("texture2d", "CompressionSettings", 8, 9),
        ("skeletalmesh", "LODInfo", 6, 11),
        ("skeletalmesh", "MinLod", 8, 13),
        ("skeletalmesh", "bHasVertexColors", 13, 18),
        ("skeletalmesh", "PhysicsAsset", 16, 23),
        ("material", "bUsedWithSkeletalMesh", 50, 73),
        ("material", "bCanMaskedBeAssumedOpaque", 92, 120),
        ("material", "StateId", 124, 156),
        ("material", "bIncludedInBaseGame", 128, 160),
    ] {
        assert_eq!(a.layout(class).unwrap().index(name, 0), Some(from));
        assert_eq!(b.layout(class).unwrap().index(name, 0), Some(to));
        assert!(a.differs(&b, class).unwrap());
    }
    assert_eq!(
        b.layout("material").unwrap().index("UsageFlagWarnings", 0),
        None
    );
    assert!(b.enums["texturecompressionsettings"].contains(&(11, "TC_BC7".into())));
    for key in ["staticmesh", "skeletalbodysetup"] {
        assert!(a.differs(&b, key).unwrap());
    }
    for key in [
        "skeleton",
        "physicsasset",
        "function",
        "scriptstruct",
        "blueprintgeneratedclass",
        "animblueprintgeneratedclass",
    ] {
        assert!(!a.differs(&b, key).unwrap(), "{key}");
    }
}

/// Decode headers independently of the export fast path. Consume every nonzero
/// value with the indicated schema and return the exact native tail boundary.
fn inspect(
    schema: &Schema,
    pkg: &Package,
    export: &Export,
    bytes: &[u8],
) -> (usize, Vec<(usize, Vec<u8>)>) {
    let class = pkg
        .native_class(export.class)
        .unwrap()
        .unwrap()
        .to_ascii_lowercase();
    let layout = schema.layout(&class).unwrap();
    let mut r = Reader::new(bytes);
    export.prefix(&mut r).unwrap();
    let header = header::decode(&mut r).unwrap();
    let mut values = Vec::new();
    let mut drops = Drops::default();
    let mut walker = Walker {
        context: pkg.context,
        dropped: &mut drops,
    };
    for f in header {
        let slot = layout.slot(f.slot).unwrap();
        let mut value = Vec::new();
        let start = r.pos;
        if !f.zero {
            walker
                .value(
                    &mut r,
                    &mut value,
                    &slot.kind,
                    Mapping {
                        from: schema,
                        to: schema,
                    },
                    1,
                )
                .unwrap_or_else(|e| panic!("{class}.{} @ {start}: {e}", slot.name));
        }
        assert_eq!(value, bytes[start..r.pos]);
        values.push((f.slot, value));
    }
    assert!(drops.is_empty());
    let boundary = r.pos;
    // UObject::Serialize calls PossiblySerializeObjectGuid immediately after UPS.
    r.flag()
        .unwrap_or_else(|e| panic!("{class} invalid GUID flag after UPS at {boundary}: {e}"));
    (boundary, values)
}

#[test]
fn ashley_round_trip_if_available() {
    let Some(paths) = real_maps() else {
        eprintln!("Skipped Ashley (set LOYAL_SP_MAPS)");
        return;
    };
    let root = std::env::var_os("LOYAL_SP_ASHLEY").map(PathBuf::from).unwrap_or_else(||
        PathBuf::from(r"E:\sp ueproject\SilverPalace\Saved\Cooked\Windows\SilverPalace\Content\ArtRes\CharRes\Hero\Ashley"));
    if !root.is_dir() {
        eprintln!("Skipped Ashley (set LOYAL_SP_ASHLEY)");
        return;
    }
    let a = load(&paths.vanilla).unwrap();
    let b = load(&paths.silver_palace).unwrap();
    let cancel = Cancellation::default();
    let temp = tempfile::tempdir().unwrap();
    let staging = temp.path();
    let files = validate::manifest(&root, GameId::SilverPalace, &cancel)
        .unwrap()
        .files;
    for file in &files {
        let to = staging.join(file);
        fs::create_dir_all(to.parent().unwrap()).unwrap();
        fs::copy(root.join(file), to).unwrap();
    }
    let stats = Remapper::new(&a, &b).run(staging, &cancel).unwrap();
    println!("Ashley {stats:?}");
    assert_eq!(
        (stats.scanned, stats.tagged, stats.unchanged, stats.exports),
        (14, 0, 3, 46)
    );
    assert!(stats.dropped.is_empty());
    assert_eq!(stats.warnings.len(), 2);
    let mut changed = 0;
    let mut decoded = 0;
    let mut generated = 0;
    let mut seen = BTreeSet::new();
    for file in &files {
        if file.extension().unwrap() == "ubulk" {
            assert_eq!(
                fs::read(root.join(file)).unwrap(),
                fs::read(staging.join(file)).unwrap()
            );
        }
        if file.extension().unwrap() != "uasset" {
            continue;
        }
        let name = file.file_stem().unwrap().to_str().unwrap();
        let old_header = fs::read(root.join(file)).unwrap();
        let old_exp = fs::read(root.join(file.with_extension("uexp"))).unwrap();
        let new_header = fs::read(staging.join(file)).unwrap();
        let new_exp = fs::read(staging.join(file.with_extension("uexp"))).unwrap();
        let before = Package::parse(&old_header).unwrap().unwrap();
        let after = Package::parse(&new_header).unwrap().unwrap();
        assert_eq!(before.exports.len(), after.exports.len());
        assert!(new_exp.ends_with(&TAG));
        let mut count = 0;
        for (src, dst) in before.exports.iter().zip(&after.exports) {
            let old = &old_exp[src.span.clone()];
            let new = &new_exp[dst.span.clone()];
            if src.class > 0 {
                generated += 1;
                assert_eq!(old, new);
                let mut r = Reader::new(new);
                dst.prefix(&mut r).unwrap();
                assert_eq!(r.pos, 0);
                let fields = header::decode(&mut r).unwrap();
                assert_eq!(fields.len(), if name == "Ashley_animbp" { 5 } else { 0 });
                continue;
            }
            let (old_tail, old_values) = inspect(&a, &before, src, old);
            let (new_tail, values) = inspect(&b, &after, dst, new);
            decoded += 1;
            assert_eq!(old[old_tail..], new[new_tail..], "{name} native tail");
            if old == new {
                continue;
            }
            count += 1;
            let key = after
                .native_class(dst.class)
                .unwrap()
                .unwrap()
                .to_ascii_lowercase();
            // Restoring the source schema must recover every byte of these
            // lossless fixtures, including the nested collision shape headers.
            let mut r = Reader::new(new);
            dst.prefix(&mut r).unwrap();
            let mut reverse = new[..r.pos].to_vec();
            let mut dropped = Drops::default();
            Walker {
                context: after.context,
                dropped: &mut dropped,
            }
            .properties(&mut r, &mut reverse, &key, Mapping { from: &b, to: &a }, 0)
            .unwrap();
            assert_eq!(r.pos, new_tail);
            assert_eq!(reverse, old[..old_tail]);
            assert!(dropped.is_empty());
            let check = |field: &str, from: usize, to: usize| {
                let source = old_values.iter().find(|v| v.0 == from).unwrap();
                let target = values.iter().find(|v| v.0 == to).unwrap();
                assert_eq!(source.1, target.1);
                assert_eq!(b.layout(&key).unwrap().index(field, 0), Some(to));
            };
            match name {
                "T_AshleyDefault_Body01_B_D" => {
                    check("CompressionSettings", 8, 9);
                    assert!(values.contains(&(9, vec![11])));
                    seen.insert(name);
                }
                "SK_AshleyDefault_C_Body01" => {
                    check("LODInfo", 6, 11);
                    check("bHasVertexColors", 13, 18);
                    check("PhysicsAsset", 16, 23);
                    seen.insert(name);
                }
                "MI_AshleyDefault_C_Body01_A" => {
                    check("bUsedWithSkeletalMesh", 50, 73);
                    check("bCanMaskedBeAssumedOpaque", 92, 120);
                    check("StateId", 124, 156);
                    check("bIncludedInBaseGame", 128, 160);
                    seen.insert(name);
                }
                _ => {}
            }
        }
        println!(
            "{name} {count}/{} changed, .uexp {} -> {} B",
            after.exports.len(),
            old_exp.len(),
            new_exp.len()
        );
        let expected = match name {
            "Ashley_animbp" | "Ashley_save" | "SK_AshleyDefault_C_Body01_Skeleton" => 0,
            "SK_AshleyDefault_C_Body01_PhysicsAsset" => 36,
            _ => 1,
        };
        assert_eq!(count, expected);
        if count == 0 {
            assert_eq!(old_header, new_header);
            assert_eq!(old_exp, new_exp);
        }
        changed += count;
    }
    assert_eq!(seen.len(), 3);
    assert_eq!(changed, stats.exports);
    println!("Re-decoded {decoded} native exports, {generated} generated CDO headers");
    assert_eq!((decoded, generated), (91, 2));
}

// Minimal real binary fixtures (no engine, dumper or retoc dependency).
type Property<'a> = (u16, u8, &'a str, &'a [u8]);
type Def<'a> = (&'a str, &'a str, u16, &'a [Property<'a>]);
const ENUM: &[u8] = &[26, 0, 0, 0, 0, 0];
const LODS: &[u8] = &[8, 9, 2, 0, 0, 0];
const PLATFORM: &[u8] = &[9, 3, 0, 0, 0];
const GUID: &[u8] = &[9, 4, 0, 0, 0];

fn usmap(version: u8, defs: &[Def]) -> Vec<u8> {
    let mut names = vec![
        "TextureCompressionSettings",
        "TC_BC7",
        "SkeletalMeshLODInfo",
        "PerPlatformInt",
        "Guid",
        "MaterialShadingModelField",
    ];
    for &(cls, parent, _, props) in defs {
        names.extend([cls, parent]);
        names.extend(props.iter().map(|p| p.2));
    }
    let index = |name: &str| (names.iter().position(|n| *n == name).unwrap() as i32).to_le_bytes();
    let mut body = (names.len() as u32).to_le_bytes().to_vec();
    for name in &names {
        body.extend((name.len() as u16).to_le_bytes());
        body.extend(name.as_bytes());
    }
    body.extend(1i32.to_le_bytes()); // enums
    body.extend(0i32.to_le_bytes());
    body.extend(1u16.to_le_bytes());
    if version == 4 {
        body.extend(11i64.to_le_bytes());
    }
    body.extend(1i32.to_le_bytes());
    body.extend((defs.len() as u32).to_le_bytes());
    for &(cls, parent, count, props) in defs {
        body.extend(index(cls));
        body.extend(if parent.is_empty() {
            (-1i32).to_le_bytes()
        } else {
            index(parent)
        });
        body.extend(count.to_le_bytes());
        body.extend((props.len() as u16).to_le_bytes());
        for &(slot, dim, name, kind) in props {
            body.extend(slot.to_le_bytes());
            body.push(dim);
            body.extend(index(name));
            body.extend(kind);
        }
    }
    let mut data = vec![0xc4, 0x30, version, 0, 0, 0, 0, 0];
    data.extend((body.len() as u32).to_le_bytes().repeat(2));
    data.extend(body);
    data
}

fn schema(defs: &[Def]) -> Schema {
    Schema::parse(&usmap(4, defs)).unwrap()
}

#[test]
fn usmap_versions_enum_static_array_and_invalid_input() {
    let defs: &[Def] = &[
        ("Parent", "", 2, &[(0, 2, "Names", &[5])]),
        ("Child", "PARENT", 1, &[(0, 1, "CompressionSettings", ENUM)]),
    ];
    for v in [3, 4] {
        let mut data = usmap(v, defs);
        let s = Schema::parse(&data).unwrap();
        let layout = s.layout("child").unwrap();
        assert_eq!(layout.index("NaMeS", 1), Some(2));
        assert_eq!(layout.slot(1).unwrap().kind, Kind::Name);
        assert_eq!(
            s.enums["texturecompressionsettings"][0].0,
            if v == 4 { 11 } else { 0 }
        );
        assert!(Schema::parse(&data[..data.len() - 1]).is_err());
        data[7] = 3;
        assert!(Schema::parse(&data)
            .err()
            .unwrap()
            .contains("compression=3"));
    }
    let s = schema(&[("Loop", "loop", 0, &[])]);
    assert!(s.layout("loop").is_err());
}

fn zeros(data: &mut Vec<u8>, len: usize) -> usize {
    let pos = data.len();
    data.resize(pos + len, 0);
    pos
}

fn put(buf: &mut [u8], pos: usize, n: usize) {
    buf[pos..pos + 4].copy_from_slice(&(n as u32).to_le_bytes());
}

fn read64(buf: &[u8], pos: usize) -> i64 {
    Reader::at(buf, pos).unwrap().i64().unwrap()
}

struct Pair {
    header: Vec<u8>,
    data: Vec<u8>,
    bulk: usize,
    toc: usize,
    resources: usize,
    rows: usize,
}

impl Pair {
    // Deliberately reverse the export table to catch index-order fixups.
    fn new(class: &str, objects: &[(u32, Vec<u8>)], filtered: bool) -> Self {
        let mut data = Vec::new();
        let mut header = TAG.to_vec();
        header.extend((-8i32).to_le_bytes());
        zeros(&mut header, 28); // versions, total header size, empty package name
        let flags: u32 = if filtered { 0x80002200 } else { 0x2200 };
        header.extend(flags.to_le_bytes());
        let names = zeros(&mut header, 16);
        if !filtered {
            zeros(&mut header, 4);
        }
        zeros(&mut header, 8);
        let tables = zeros(&mut header, 16);
        zeros(&mut header, 36);
        if !filtered {
            zeros(&mut header, 16);
        }
        zeros(&mut header, 4 + 28 + 20); // generations, two engine versions, through registry
        let bulk = zeros(&mut header, 28);
        let toc = zeros(&mut header, 12);
        let name_start = header.len();
        put(&mut header, names, 3);
        put(&mut header, names + 4, name_start);
        for name in ["None", class, "Test"] {
            header.extend((name.len() as i32 + 1).to_le_bytes());
            header.extend(name.as_bytes());
            zeros(&mut header, 5);
        }
        let import = zeros(&mut header, if filtered { 32 } else { 40 });
        put(&mut header, import + 20, 1);
        put(&mut header, tables + 8, 1);
        put(&mut header, tables + 12, import);
        let rows = zeros(&mut header, objects.len() * 96);
        put(&mut header, tables, objects.len());
        put(&mut header, tables + 4, rows);
        let resources = zeros(&mut header, 8 + 4 * 44);
        put(&mut header, toc + 8, resources);
        put(&mut header, resources, 1);
        put(&mut header, resources + 4, 4);
        let size = header.len();
        put(&mut header, 28, size);
        for (i, (flags, bytes)) in objects.iter().enumerate() {
            let offset = rows + 96 * (objects.len() - 1 - i);
            put(&mut header, offset, u32::MAX as usize);
            put(&mut header, offset + 16, 2);
            put(&mut header, offset + 24, *flags as usize);
            put(&mut header, offset + 28, bytes.len());
            put(&mut header, offset + 36, size + data.len());
            data.extend(bytes);
        }
        let end = data.len();
        for (i, (offset, owner, flags)) in [
            (objects[0].1.len() - 1, objects.len(), 0x40), // inline owner
            (end - 1, 0, 0x40),                            // inline inferred
            (end, 1, 1),                                   // .uexp suffix
            (500, 1, 0x101),                               // separate .ubulk
        ]
        .into_iter()
        .enumerate()
        {
            let row = resources + 8 + i * 44;
            put(&mut header, row + 4, offset);
            header[row + 12..row + 20].fill(255);
            put(&mut header, row + 20, 1);
            put(&mut header, row + 28, 1);
            put(&mut header, row + 36, owner);
            put(&mut header, row + 40, flags);
        }
        put(&mut header, bulk, size + end);
        put(&mut header, toc, size + end + 1);
        data.extend([0xab, 0xcd, 0xef]);
        data.extend(TAG);
        Self {
            header,
            data,
            bulk,
            toc,
            resources,
            rows,
        }
    }

    fn rewrite(&mut self, from: &Schema, to: &Schema) -> Report {
        let mut engine = Remapper::new(from, to);
        let pkg = Package::parse(&self.header).unwrap().unwrap();
        if let Some(data) = pkg
            .remap(&mut self.header, &self.data, &mut engine)
            .unwrap()
        {
            self.data = data;
        }
        engine.report
    }
}

fn properties(slots: &[(usize, bool)], body: &[u8]) -> Vec<u8> {
    let fields: Vec<_> = slots
        .iter()
        .map(|&(slot, zero)| Field { slot, zero })
        .collect();
    let mut output = Vec::new();
    header::encode(&fields, &mut output);
    output.extend(body);
    output
}

fn object(slots: &[(usize, bool)], body: &[u8]) -> Vec<u8> {
    let mut bytes = vec![0; 4];
    bytes.extend(properties(slots, body));
    bytes.extend([0, 0, 0, 0, 0xab, 0xcd]);
    bytes
}

fn texture_maps() -> (Schema, Schema) {
    let src = schema(&[
        ("Texture2D", "Texture", 5, &[]),
        (
            "Texture",
            "",
            4,
            &[(2, 1, "LODBias", &[2]), (3, 1, "CompressionSettings", ENUM)],
        ),
    ]);
    let dst = schema(&[
        ("texture2d", "texture", 5, &[]),
        (
            "TEXTURE",
            "",
            5,
            &[
                (2, 1, "LODBias", &[2]),
                (3, 1, "PlatformOverrideMipBias", PLATFORM),
                (4, 1, "CompressionSettings", ENUM),
            ],
        ),
    ]);
    (src, dst)
}

#[test]
fn texture_split_fragments_fix_offsets_in_physical_order_and_preserve_suffix() {
    let (src, dst) = texture_maps();
    let bytes = [3, 0, 0, 0, 11];
    let old = object(&[(7, false), (8, false)], &bytes);
    let new = object(&[(7, false), (9, false)], &bytes);
    assert_eq!(new.len(), old.len() + 2);
    let mut pair = Pair::new(
        "TEXTURE2D",
        &[(0, old.clone()), (0x10, old[4..].to_vec())],
        true,
    );
    let before = pair.header.clone();
    let report = pair.rewrite(&src, &dst);
    assert_eq!(report.exports, 2);
    assert_eq!(
        pair.data,
        [&new[..], &new[4..], &[0xab, 0xcd, 0xef], &TAG].concat()
    );
    for (pos, delta) in [
        (pair.rows + 28, 2),
        (pair.rows + 36, 2),
        (pair.rows + 96 + 28, 2),
        (pair.rows + 96 + 36, 0),
        (pair.bulk, 4),
        (pair.toc, 4),
    ] {
        assert_eq!(read64(&pair.header, pos), read64(&before, pos) + delta);
    }
    for (i, delta) in [2, 4, 4, 0].into_iter().enumerate() {
        let offset = pair.resources + 12 + 44 * i;
        assert_eq!(
            read64(&pair.header, offset),
            read64(&before, offset) + delta
        );
        assert_eq!(read64(&pair.header, offset + 8), -1);
    }
}

#[test]
fn mesh_case_insensitive_nested_array_and_bool_mask() {
    let src = schema(&[
        (
            "SkeletalMesh",
            "",
            14,
            &[
                (6, 1, "LODInfo", LODS),
                (8, 1, "MinLod", PLATFORM),
                (13, 1, "bHasVertexColors", &[1]),
            ],
        ),
        (
            "SkeletalMeshLODInfo",
            "",
            2,
            &[(0, 1, "bFirst", &[1]), (1, 1, "bSecond", &[1])],
        ),
    ]);
    let dst = schema(&[
        (
            "SkeletalMesh",
            "",
            19,
            &[
                (11, 1, "LODInfo", LODS),
                (13, 1, "MinLOD", PLATFORM),
                (18, 1, "bHasVertexColors", &[1]),
            ],
        ),
        (
            "skeletalmeshlodinfo",
            "",
            3,
            &[
                (0, 1, "bSecond", &[1]),
                (1, 1, "Inserted", &[2]),
                (2, 1, "bFirst", &[1]),
            ],
        ),
    ]);
    let old_lod = properties(&[(0, true), (1, false)], &[1]);
    let new_lod = properties(&[(0, false), (2, true)], &[1]);
    let body = |item: &[u8]| [&[2, 0, 0, 0][..], item, item, &[1, 0, 0, 0, 5, 0, 0, 0, 1]].concat();
    let old = object(&[(6, false), (8, false), (13, false)], &body(&old_lod));
    let mut pair = Pair::new("SkeletalMesh", &[(0, old)], false);
    let report = pair.rewrite(&src, &dst);
    assert!(report.dropped.is_empty());
    let expected = object(&[(11, false), (13, false), (18, false)], &body(&new_lod));
    assert_eq!(pair.data[..expected.len()], expected);
}

#[test]
fn material_drops_vanilla_only_property_and_shrinks_serial_size() {
    let src = schema(&[(
        "Material",
        "",
        125,
        &[
            (120, 1, "UsageFlagWarnings", &[19]),
            (124, 1, "StateId", GUID),
        ],
    )]);
    let dst = schema(&[("Material", "", 157, &[(156, 1, "StateId", GUID)])]);
    let old = object(
        &[(120, false), (124, false)],
        &[&[1, 2, 3, 4][..], &[9; 16]].concat(),
    );
    let new = object(&[(156, false)], &[9; 16]);
    let mut pair = Pair::new("Material", &[(0, old.clone())], true);
    let bulk = read64(&pair.header, pair.bulk);
    let report = pair.rewrite(&src, &dst);
    assert_eq!(report.dropped["material.UsageFlagWarnings"], 1);
    assert_eq!(new.len(), old.len() - 4);
    assert_eq!(pair.data[..new.len()], new);
    assert_eq!(read64(&pair.header, pair.rows + 28), new.len() as i64);
    assert_eq!(read64(&pair.header, pair.bulk), bulk - 4);
}

#[test]
fn tagged_empty_and_identical_exports_are_byte_exact_and_cancellable() {
    let (a, b) = texture_maps();
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let mut tagged = Pair::new("Texture2D", &[(0, vec![255])], true);
    // No sidecar, no valid export table. The flags suffice to skip it.
    put(&mut tagged.header, 36, 0x80000200);
    tagged.header.truncate(40);
    fs::write(root.join("tagged.uasset"), &tagged.header).unwrap();
    let empty = Pair::new("Texture2D", &[(0, vec![0, 0, 0, 0, 12, 1, 42])], true);
    fs::write(root.join("empty.UASSET"), &empty.header).unwrap();
    fs::write(root.join("empty.UEXP"), &empty.data).unwrap();
    let cancel = Cancellation::default();
    let report = Remapper::new(&a, &b).run(root, &cancel).unwrap();
    assert_eq!((report.tagged, report.unchanged, report.exports), (1, 1, 0));
    assert_eq!(fs::read(root.join("tagged.uasset")).unwrap(), tagged.header);
    assert_eq!(fs::read(root.join("empty.UEXP")).unwrap(), empty.data);
    let opaque = Pair::new("Texture2D", &[(0, vec![0xff])], true);
    fs::write(root.join("empty.UEXP"), &opaque.data).unwrap();
    fs::write(root.join("empty.UASSET"), &opaque.header).unwrap();
    assert_eq!(
        Remapper::new(&a, &a).run(root, &cancel).unwrap().unchanged,
        1
    );
    let error = Remapper::new(&a, &b)
        .run(root, &cancel)
        .unwrap_err()
        .to_string();
    assert!(error.contains("Texture2D") && error.contains("empty.UASSET"));
    assert_eq!(fs::read(root.join("empty.UEXP")).unwrap(), opaque.data);
    assert_eq!(fs::read(root.join("empty.UASSET")).unwrap(), opaque.header);
    cancel.cancel();
    assert!(matches!(
        Remapper::new(&a, &b).run(root, &cancel),
        Err(crate::models::BuildError::Cancelled)
    ));
}

#[test]
fn transitive_only_change_widens_material_field_and_checks_override_prefix() {
    let maps = |kind: u8| {
        schema(&[
            (
                "Material",
                "",
                1,
                &[(0, 1, "ShadingModels", &[9, 5, 0, 0, 0])],
            ),
            (
                "MaterialShadingModelField",
                "",
                1,
                &[(0, 1, "ShadingModelField", &[kind])],
            ),
        ])
    };
    let (a, b) = (maps(20), maps(19));
    assert!(a.differs(&b, "material").unwrap());
    let make = |value: &[u8]| {
        let mut obj = object(&[(0, false)], &properties(&[(0, false)], value));
        obj[0] = 1;
        obj.insert(4, 0);
        obj
    };
    let mut pair = Pair::new("Material", &[(0, make(&[0xfe, 0xca]))], true);
    let package = Package::parse(&pair.header).unwrap().unwrap();
    pair.data[4] = 2;
    assert!(package
        .remap(&mut pair.header, &pair.data, &mut Remapper::new(&a, &b))
        .unwrap_err()
        .contains("FOverriddenPropertySet"));
    pair.data[4] = 0;
    *pair.data.last_mut().unwrap() = 0;
    assert!(package
        .remap(&mut pair.header, &pair.data, &mut Remapper::new(&a, &b))
        .unwrap_err()
        .contains("PACKAGE_FILE_TAG"));
    *pair.data.last_mut().unwrap() = TAG[3];
    assert_eq!(pair.rewrite(&a, &b).exports, 1);
    let expected = make(&[0xfe, 0xca, 0, 0]);
    assert_eq!(pair.data[..expected.len()], expected);
}

fn check_value(kind: Kind, bytes: &[u8], context: Context) {
    let s = schema(&[]);
    let maps = Mapping { from: &s, to: &s };
    let mut dropped = Drops::default();
    let mut walker = Walker {
        context,
        dropped: &mut dropped,
    };
    let mut r = Reader::new(bytes);
    let mut out = vec![];
    walker.value(&mut r, &mut out, &kind, maps, 0).unwrap();
    assert_eq!(r.remaining(), 0, "{kind:?}");
    assert_eq!(out, bytes);
    if !bytes.is_empty() {
        let mut short = Reader::new(&bytes[..bytes.len() - 1]);
        assert!(
            walker
                .value(&mut short, &mut Vec::new(), &kind, maps, 0)
                .is_err(),
            "{kind:?}"
        );
    }
}

#[test]
fn containers_and_native_variable_widths() {
    let ctx = Context::default();
    let optional = Kind::Optional(Box::new(Kind::Int16));
    check_value(
        Kind::Set(Box::new(Kind::Byte)),
        &[1, 0, 0, 0, 5, 2, 0, 0, 0, 6, 7],
        ctx,
    );
    check_value(
        Kind::Map(Box::new(Kind::Byte), Box::new(optional)),
        &[
            1, 0, 0, 0, 7, 2, 0, 0, 0, 1, 0, 0, 0, 0, 2, 1, 0, 0, 0, 12, 34,
        ],
        ctx,
    );
    check_value(Kind::Enum(Box::new(Kind::Int64), "e".into()), &[42; 8], ctx);
    check_value(
        Kind::FieldPath,
        &[&[2, 0, 0, 0][..], &[0; 20]].concat(),
        ctx,
    );
    check_value(
        Kind::Multicast,
        &[&[2, 0, 0, 0][..], &[0; 24]].concat(),
        ctx,
    );
    check_value(Kind::SoftObject, &[0; 20], ctx);
    check_value(
        Kind::SoftObject,
        &[9, 0, 0, 0],
        Context {
            indexed_paths: true,
            ..ctx
        },
    );
    check_value(Kind::Str, &[254, 255, 255, 255, 42, 0, 0, 0], ctx);
    check_value(
        Kind::Struct("skeletalmeshsamplingregionbuiltdata".into()),
        &[0; 24],
        ctx,
    );
    check_value(
        Kind::Struct("perqualitylevelint".into()),
        &[1, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0, 5, 0, 0, 0],
        ctx,
    );
    check_value(
        Kind::Struct("moviescenefloatchannel".into()),
        &[&[0, 0, 4, 0, 0, 0, 0, 0, 0, 0, 24][..], &[0; 27]].concat(),
        ctx,
    );
    check_value(
        Kind::Array(Box::new(Kind::Struct("richcurvekey".into()))),
        &[&[2, 0, 0, 0][..], &[0; 54]].concat(),
        ctx,
    );
}

#[test]
fn all_cooked_text_histories() {
    let none = [0, 0, 0, 0, 255, 0, 0, 0, 0];
    let ctx = Context {
        none_name: Some(1),
        ..Context::default()
    };
    for tag in -1i8..=12 {
        let mut text = vec![0, 0, 0, 0, tag as u8];
        match tag {
            -1 => text.extend([1, 0, 0, 0, 2, 0, 0, 0, b'x', 0]),
            0 => text.extend([0; 12]),
            1..=3 => {
                text.extend(none);
                text.extend(1i32.to_le_bytes());
                if tag != 2 {
                    text.extend([0; 4]);
                }
                text.push(5); // gender, uint8 in FFormatArgumentData
                text.extend(vec![0; if tag == 3 { 1 } else { 8 }]);
            }
            4..=6 => {
                if tag == 6 {
                    text.extend([0; 4]);
                }
                text.push(2);
                text.extend([0; 4]);
                text.extend([1, 0, 0, 0]);
                text.extend([0; 29]);
            }
            7 | 8 => text.extend([0; 17]),
            9 => {
                text.extend([0; 8]);
                text.extend([5, 0]);
                text.extend([0; 12]);
            }
            10 => {
                text.extend(none);
                text.push(0);
            }
            11 | 12 => text.extend([0; 12]),
            _ => unreachable!(),
        }
        check_value(Kind::Text, &text, ctx);
    }
}
