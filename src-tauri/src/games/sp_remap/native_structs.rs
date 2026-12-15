//! UE 5.4 cooked struct serializers. Sizes are archive sizes, without C++ padding.
//! A reflected struct may have operator<< without opting into WithSerializer.
//! In particular Transform, BoxSphereBounds, MaterialShadingModelField,
//! SmartNameContainer, GameplayTag and BoneReference use regular UPS as fields.
use super::{binary::Reader, Result};

pub(super) enum Layout {
    Fixed(usize),
    SoftPath,
    Platform(usize),
    Quality,
    TagContainer,
    Sampler,
    Region,
    NetId,
    CurveChannel(usize),
    Event,
    EntityTree,
    // Native serializers which also call SerializeItem / SerializeTaggedProperties.
    Reflected,
    Nanite,
    Niagara,
    Inline,
    Segment,
    SubSequenceTree,
}

pub(super) fn layout(key: &str) -> Layout {
    use Layout::*;
    match key {
        // CoreUObject/NoExportTypes.h and Property.cpp. Large World Coordinates
        // use doubles unless the reflected name explicitly selects floats.
        "guid" | "linearcolor" | "vector2d" | "plane4f" | "quat4f" | "vector4f" | "sphere3f"
        | "int64point" | "uint64point" | "int64vector2" | "uint64vector2" | "intvector4"
        | "uintvector4" | "int32vector4" | "uint32vector4" => Fixed(16),
        "color" | "packednormal" | "packedrgb10a2n" | "framenumber" => Fixed(4),
        "intpoint" | "uintpoint" | "int32point" | "uint32point" | "intvector2" | "uintvector2"
        | "int32vector2" | "uint32vector2" | "vector2f" | "packedrgba16n" | "datetime"
        | "timespan" => Fixed(8),
        // SlateVector2.cpp serializes this wrapper as FVector2f (X, Y), without a UPS header.
        "deprecateslatevector2d" => Fixed(8),
        "vector3f" | "rotator3f" | "intvector" | "uintvector" | "int32vector" | "uint32vector"
        | "int32vector3" | "uint32vector3" => Fixed(12),
        "vector" | "vector3d" | "rotator" | "rotator3d" | "ray3f" | "int64vector"
        | "uint64vector" | "int64vector3" | "uint64vector3" => Fixed(24),
        "vector4" | "vector4d" | "plane" | "plane4d" | "quat" | "quat4d" | "sphere"
        | "sphere3d" | "int64vector4" | "uint64vector4" => Fixed(32),
        "twovectors" | "ray" | "ray3d" => Fixed(48),
        "box" | "box3d" => Fixed(49),
        "box3f" => Fixed(25),
        "box2d" => Fixed(33),
        "box2f" => Fixed(17),
        "orientedbox" => Fixed(120),
        "matrix44f" => Fixed(64),
        "matrix" | "matrix44d" => Fixed(128),
        "transform3f" => Fixed(40),
        "transform3d" => Fixed(80),
        "softobjectpath" | "softclasspath" => SoftPath,
        "perplatformint" | "perplatformfloat" | "perplatformbool" | "freezableperplatformfloat" => {
            Platform(4)
        }
        "perplatformframerate" => Platform(8),
        "perqualitylevelint" | "perqualitylevelfloat" => Quality,
        "gameplaytagcontainer" => TagContainer,
        "uniquenetidrepl" => NetId,
        "richcurvekey" => Fixed(27),
        "simplecurvekey" | "smartname" => Fixed(8),
        "keyhandlemap" | "moviescenekeyhandlemap" => Fixed(0), // only in transactions
        "skeletalmeshsamplinglodbuiltdata" | "weightedrandomsampler" => Sampler,
        "skeletalmeshsamplingregionbuiltdata" => Region,
        "navagentselector" => Fixed(4),
        // MaterialShared.cpp: object, output index, input FName, five int32 masks.
        "expressioninput" | "materialattributesinput" => Fixed(36),
        "colormaterialinput"
        | "scalarmaterialinput"
        | "shadingmodelmaterialinput"
        | "substratematerialinput" => Fixed(44),
        "vectormaterialinput" => Fixed(52),
        "vector2materialinput" => Fixed(48),
        "materialoverridenanite" => Nanite,
        "moviescenesequenceid" | "moviescenetrackidentifier" | "moviescenesegmentidentifier" => {
            Fixed(4)
        }
        "moviesceneframerange" => Fixed(10),
        "moviesceneevaluationkey" | "moviescenetrackinstanceinput" => Fixed(12),
        "moviescenetangentdata" => Fixed(17),
        "moviescenefloatvalue" => Fixed(24),
        "moviescenedoublevalue" => Fixed(28),
        "moviescenefloatchannel" => CurveChannel(4),
        "moviescenedoublechannel" => CurveChannel(8),
        "moviesceneeventparameters" => Event,
        "moviesceneevaluationfieldentitytree" => EntityTree,
        "moviescenesubsequencetree" => SubSequenceTree,
        "moviescenesegment" => Segment,
        "moviesceneevaltemplateptr"
        | "moviescenetrackimplementationptr"
        | "moviescenesequenceinstancedataptr" => Inline,
        "niagaravariablecommonreference" => Fixed(12),
        "niagaravariable"
        | "niagaravariablebase"
        | "niagaravariablewithoffset"
        | "niagaradatachannelvariable" => Niagara,
        _ => Reflected,
    }
}

pub(super) fn dependency(key: &str) -> Option<&str> {
    match layout(key) {
        Layout::Reflected | Layout::Nanite => Some(key),
        Layout::Niagara => Some("niagaratypedefinition"),
        Layout::Segment => Some("sectionevaluationdata"),
        Layout::SubSequenceTree => Some("moviescenewarpcounter"),
        // The actual reflected type only exists in the serialized payload.
        Layout::Inline => Some("<dynamic MovieScene type>"),
        _ => None,
    }
}

// FLinkerSave::operator<<(FSoftObjectPath&) uses a package index only if
// a soft path table was built. Otherwise it saves two FNames and an FString.
pub(super) fn soft_path(r: &mut Reader, indexed: bool) -> Result<()> {
    if indexed {
        return r.skip(4);
    }
    r.skip(16)?;
    r.skip_string()
}

pub(super) fn tree_prefix(r: &mut Reader) -> Result<()> {
    r.skip(26)?; // two range bounds, parent handle, children ID and data ID
    r.array(12)?;
    r.array(26)?;
    r.array(12)
}

pub(super) fn skip(r: &mut Reader, layout: Layout, indexed: bool) -> Result<()> {
    use Layout::*;
    match layout {
        Fixed(n) => r.skip(n),
        SoftPath => soft_path(r, indexed),
        Platform(size) => {
            let cooked = r.flag()?;
            r.skip(size)?;
            if !cooked {
                r.array(8 + size)?;
            }
            Ok(())
        }
        Quality => {
            r.flag()?;
            r.skip(4)?;
            r.array(8) // TMap<int32, int32/float>
        }
        TagContainer => r.array(8),
        Sampler | Region => {
            let region = matches!(layout, Region);
            if region {
                r.array(4)?; // triangle indices
                r.array(4)?; // bones
            }
            r.array(4)?; // probability
            r.array(4)?; // alias
            r.skip(4)?; // total weight
            if region {
                r.array(4)?;
            }
            Ok(())
        }
        NetId => {
            if r.count()? > 0 {
                r.skip(8)?;
                r.skip_string()?;
            }
            Ok(())
        }
        CurveChannel(size) => {
            r.skip(2)?;
            for _ in 0..2 {
                let stride = r.count()?;
                if stride == 0 {
                    return Err("MovieScene 通道步长为零".into());
                }
                r.array(stride)?;
            }
            // Default, bHasDefaultValue, tick resolution and bShowCurve.
            r.skip(size + 16)
        }
        EntityTree => {
            tree_prefix(r)?;
            r.array(8)
        }
        Event => {
            soft_path(r, indexed)?;
            r.array(1)
        }
        _ => Err("此结构需要递归解析".into()),
    }
}
