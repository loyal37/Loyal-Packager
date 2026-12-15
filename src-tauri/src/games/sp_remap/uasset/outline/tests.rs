use super::{is_body, repair};

fn words(data: &mut Vec<u8>, values: &[u32]) {
    data.extend(values.iter().flat_map(|n| n.to_le_bytes()));
}

// A placeholder triangle, a custom body quad and a painted skin quad.
// Return its absolute color offset in each inline LOD for exact byte comparisons.
fn fixture(widths: &[u8]) -> (Vec<u8>, Vec<usize>) {
    let mut data = Vec::new();
    let mut offsets = Vec::new();
    let lods = widths.len() as u8;
    words(&mut data, &[1, lods.into()]); // bCooked, LODRenderData
    for &width in widths {
        data.extend([5, 0]);
        words(&mut data, &[0, 1, 1]); // cooked out, inline, one required bone
        data.extend(0u16.to_le_bytes());
        words(&mut data, &[3]);
        for (slot, base, first, triangles) in [(0u16, 0, 0, 1), (1, 3, 3, 2), (2, 7, 9, 2)] {
            data.extend([5, u8::from(slot != 0)]);
            data.extend(slot.to_le_bytes());
            words(&mut data, &[first, triangles, 0]);
            data.push(3); // tangent mask channel
            words(&mut data, &[1, 1, base, 0, 1]); // shadows, RT, vertex, cloth, bone count
            data.extend(0u16.to_le_bytes());
            words(&mut data, &[triangles + 2, 4]); // NumVertices, MaxBoneInfluences
            data.extend((-1i16).to_le_bytes());
            data.extend([0; 20]); // ClothingData
            if slot == 0 {
                words(&mut data, &[1, 0, 3]); // duplicated vertices and per-vertex ranges
                data.extend([0; 24]);
            }
            words(&mut data, &[0]); // bDisabled
        }
        words(&mut data, &[1]); // ActiveBoneIndices
        data.extend(0u16.to_le_bytes());
        let size = data.len();
        words(&mut data, &[0]);
        data.extend([5, 0, width]);
        words(&mut data, &[width.into(), 15]);
        for i in [0u32, 1, 2, 3, 4, 5, 5, 4, 6, 7, 8, 9, 9, 8, 10] {
            data.extend(&i.to_le_bytes()[..width as usize]);
        }
        words(&mut data, &[12, 11, 12, 11]);
        for i in 0..3 {
            let x = (i * 2) as f32;
            for v in [x, 0., 0., x + 1., 0., 0., x, 1., 0.] {
                data.extend(v.to_le_bytes());
            }
            if i > 0 {
                for v in [x + 1., 1., 0.] {
                    data.extend(v.to_le_bytes());
                }
            }
        }
        data.extend([5, 0]);
        words(&mut data, &[1, 11, 0, 0, 8, 11]); // UV and tangent metadata
        for _ in 0..11 {
            data.extend([127, 0, 0, 127, 0, 0, 127, 127]);
        }
        words(&mut data, &[4, 11]);
        data.extend([0; 44]); // half-precision UV
        data.extend([5, 0]);
        words(&mut data, &[0, 4, 44, 11, 0, 0, 1, 88]); // skin weights
        for _ in 0..11 {
            data.extend([0, 0, 0, 0, 255, 0, 0, 0]);
        }
        data.extend([5, 0]);
        words(&mut data, &[0, 4, 0]); // empty weight lookup
        data.extend([5, 0]);
        words(&mut data, &[4, 11, 4, 11]);
        data.extend([0, 0, 0, 255].repeat(3)); // single-triangle placeholder
        offsets.push(data.len());
        data.extend([
            55, 255, 255, 255, 55, 180, 20, 255, 55, 0, 9, 255, 55, 0, 5, 255,
        ]);
        data.extend([
            55, 255, 255, 255, 56, 255, 255, 255, 55, 255, 255, 254, 55, 0, 0, 255,
        ]);
        data.extend([0; 16]);
        data.extend([5, 1]);
        let len = (data.len() - size - 4) as u32;
        data[size..size + 4].copy_from_slice(&len.to_le_bytes());
    }
    data.extend([lods, lods, 0, 0, 0, 0]);
    (data, offsets)
}

const BODY_SLOTS: [bool; 3] = [true, true, true];

#[test]
fn leaves_placeholders_and_unselected_sections_unchanged() {
    let (mut data, _) = fixture(&[2]);
    let before = data.clone();
    assert_eq!(repair(&mut data, &[true, false, true]).unwrap(), 0);
    assert_eq!(data, before);
}

#[test]
fn recognizes_skin_materials_on_custom_slots_but_excludes_clothing() {
    assert!(is_body("Body", None));
    assert!(is_body("skin01_A01", None));
    assert!(is_body("MySlot", Some("MI_Character_C_Skin01_A_Inst")));
    assert!(!is_body("Body01_A01", Some("MI_Character_C_Body01_A")));
    assert!(!is_body("Cape", Some("MI_SkinnedCloth")));
}

#[test]
fn repairs_only_invalid_uniform_ba_across_inline_lods() {
    let (mut data, offsets) = fixture(&[2, 4]);
    let mut expected = data.clone();
    for start in offsets {
        for vertex in expected[start..start + 16].chunks_exact_mut(4) {
            vertex[0] = 128;
            vertex[3] = 128;
        }
    }
    assert_eq!(repair(&mut data, &BODY_SLOTS).unwrap(), 8);
    assert_eq!(data, expected);
    assert_eq!(repair(&mut data, &BODY_SLOTS).unwrap(), 0);
    assert_eq!(data, expected);
}

#[test]
fn preserves_forward_normals_and_painted_sections() {
    let (mut data, offsets) = fixture(&[4]);
    let start = offsets[0];
    for vertex in data[start..start + 16].chunks_exact_mut(4) {
        vertex[0] = 96;
        vertex[3] = 150;
    }
    let before = data.clone();
    assert_eq!(repair(&mut data, &BODY_SLOTS).unwrap(), 0);
    assert_eq!(data, before);
}

#[test]
fn malformed_second_lod_leaves_first_lod_intact() {
    let (mut data, offsets) = fixture(&[2, 4]);
    let count = offsets[1] - 3 * 4 - 4; // Color bulk count
    data[count..count + 4].copy_from_slice(&u32::MAX.to_le_bytes());
    let before = data.clone();
    assert!(repair(&mut data, &BODY_SLOTS).is_err());
    assert_eq!(data, before);
}
