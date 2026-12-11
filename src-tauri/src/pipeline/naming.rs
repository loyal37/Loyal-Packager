use super::EXTENSIONS;
use crate::models::OutputPreview;
use std::{fs, path::Path};

pub fn try_parse(name: &str) -> Option<(&str, Option<u32>)> {
    let suffix = name.as_bytes().last_chunk::<2>()?;
    if !suffix.eq_ignore_ascii_case(b"_P") {
        return None;
    }
    let stem = &name[..name.len() - 2];
    if stem.is_empty() {
        return None;
    }
    if let Some((base, digits)) = stem.rsplit_once('_') {
        if !base.is_empty()
            && (1..=9).contains(&digits.len())
            && digits.bytes().all(|b| b.is_ascii_digit())
        {
            return Some((base, digits.parse().ok()));
        }
    }
    Some((stem, None))
}

// .NET OrdinalIgnoreCase uses single-character casing. In particular it never
// expands ß into SS, or folds the dotless i / long s into ASCII. For characters
// with an expanded uppercase form, lowercase keeps the single Greek case pair.
fn ordinal_key(c: char) -> char {
    if matches!(c, 'ı' | 'ſ') {
        return c;
    }
    let mut upper = c.to_uppercase();
    let first = upper.next().unwrap();
    if upper.next().is_some() {
        c.to_lowercase().next().unwrap()
    } else {
        first
    }
}

pub fn next_name<S: AsRef<str>>(typed: &str, files: impl IntoIterator<Item = S>) -> String {
    let Some((base, number)) = try_parse(typed) else {
        return typed.to_owned();
    };
    let mut next = number.unwrap_or(1);
    for file in files {
        let leaf = file.as_ref().rsplit(['/', '\\']).next().unwrap_or_default();
        let Some((stem, ext)) = leaf.rsplit_once('.') else {
            continue;
        };
        if !EXTENSIONS.iter().any(|e| e.eq_ignore_ascii_case(ext)) {
            continue;
        }
        if let Some((other_base, other_number)) = try_parse(stem) {
            if base
                .chars()
                .map(ordinal_key)
                .eq(other_base.chars().map(ordinal_key))
            {
                next = next.max(other_number.unwrap_or(0) + 1);
            }
        }
    }
    format!("{base}_{next}_P")
}

pub fn resolve_output_name(dir: &Path, typed: &str, auto_number: bool) -> OutputPreview {
    let typed = typed.trim();
    let name = if auto_number && try_parse(typed).is_some() {
        let entries = fs::read_dir(dir)
            .into_iter()
            .flatten()
            .filter_map(Result::ok)
            .filter(|entry| entry.path().is_file())
            .map(|entry| entry.file_name().to_string_lossy().into_owned());
        next_name(typed, entries)
    } else {
        typed.to_owned()
    };
    let existing = EXTENSIONS
        .iter()
        .map(|ext| format!("{name}.{ext}"))
        .filter(|leaf| !dir.as_os_str().is_empty() && dir.join(leaf).is_file())
        .collect();
    OutputPreview { name, existing }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_only_the_final_ascii_rank() {
        for (name, expected) in [
            ("", None),
            ("_p", None),
            ("中文", None),
            ("a_P ", None),
            ("A_P", Some(("A", None))),
            ("A_000_p", Some(("A", Some(0)))),
            ("_5_P", Some(("_5", None))),
            ("A__P", Some(("A_", None))),
            ("A_1_02_P", Some(("A_1", Some(2)))),
            ("A_-1_P", Some(("A_-1", None))),
            ("A_９_P", Some(("A_９", None))),
            ("x_999999999_P", Some(("x", Some(999999999)))),
            ("x_1234567890_P", Some(("x_1234567890", None))),
        ] {
            assert_eq!(try_parse(name), expected, "{name}");
        }
    }

    #[test]
    fn reference_ranking_cases() {
        for (name, files, expected) in [
            ("Mod_P", vec![], "Mod_1_P"),
            (
                "Mod_P",
                vec!["Mod_P.pak", "Mod_P.utoc", "Mod_P.ucas"],
                "Mod_1_P",
            ),
            (
                "Mod_P",
                vec!["Mod_1_P.pak", "Mod_4_P.ucas", "mod_2_p.UTOC"],
                "Mod_5_P",
            ),
            ("Mod_5_P", vec![], "Mod_5_P"),
            ("Mod_5_P", vec!["Mod_5_P.pak"], "Mod_6_P"),
            ("Mod_5_P", vec!["Mod_7_P.pak"], "Mod_8_P"),
            ("Mod_9_P", vec!["Mod_7_P.pak"], "Mod_9_P"),
            (
                "Mod_P",
                vec![
                    "Mod_Cloth_3_P.pak",
                    "Other_9_P.pak",
                    "Mod_8_P.pak.0123.tmp",
                    "Mod_8_P.txt",
                ],
                "Mod_1_P",
            ),
            (
                "My_Mod_P",
                vec!["My_Mod_2_P.utoc", "My_3_P.pak"],
                "My_Mod_3_P",
            ),
            ("mod_p", vec!["some/path/MOD_2_P.pak"], "mod_3_P"),
            ("Mod", vec!["Mod_3_P.pak"], "Mod"),
            ("A_0_p", vec![], "A_0_P"),
            ("A_00_p", vec!["A_p.PAK"], "A_1_P"),
            (
                "模型.p_P",
                vec!["模型.p_999999999_P.ucas"],
                "模型.p_1000000000_P",
            ),
        ] {
            assert_eq!(next_name(name, files), expected);
        }
    }

    #[test]
    fn resolves_files_only_and_previews_overwrites() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        assert_eq!(
            resolve_output_name(&dir.join("missing"), " M_P ", true).name,
            "M_1_P"
        );
        fs::create_dir(dir.join("M_9_P.utoc")).unwrap();
        fs::write(dir.join("M_2_P.ucas"), []).unwrap();
        assert_eq!(resolve_output_name(dir, "M_P", true).name, "M_3_P");
        let off = resolve_output_name(dir, " M_2_P ", false);
        assert_eq!(off.name, "M_2_P");
        assert_eq!(off.existing, ["M_2_P.ucas"]);
    }

    #[test]
    fn ordinal_case_comparison_never_expands_a_character() {
        assert_eq!(next_name("Straße_P", ["STRASSE_6_P.utoc"]), "Straße_1_P");
        assert_eq!(next_name("i_P", ["ı_6_P.utoc"]), "i_1_P");
        assert_eq!(next_name("s_P", ["ſ_6_P.utoc"]), "s_1_P");
        assert_eq!(next_name("Éςᾀ_P", ["éσᾈ_2_P.pak"]), "Éςᾀ_3_P");
    }
}
