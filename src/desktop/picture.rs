//! Optional single-pass picture controls. The default path does not create
//! a file, change the decoder, or copy frames back to the CPU.
use std::io::{self, Write};

const BOOST: &str = include_str!("../../Ui/assets/shaders/raw/boost.glsl");
const FILTER: &str = include_str!("../../Ui/assets/shaders/raw/picture.glsl");

pub(super) fn shader(
    noise: usize,
    detail: usize,
    flip: usize,
    light: bool,
) -> io::Result<Option<tempfile::NamedTempFile>> {
    if noise == 0 && detail == 0 && flip == 0 && !light {
        return Ok(None);
    }
    let filtering = noise != 0 || detail != 0;
    let noise = ["0.0", "0.32", "0.58", "0.82"][noise.min(3)];
    let detail = ["0.0", "0.28", "0.54", "0.86"][detail.min(3)];
    // No user text or media path is ever evaluated as shader source. Keep the
    // generated file alive for the renderer's lifetime, including VO changes.
    let mut file = tempfile::Builder::new().suffix(".glsl").tempfile()?;
    // MAIN sees different rotation stages on the two D3D11 renderers.
    // OUTPUT consistently sees the final orientation, before subtitle blending.
    let stage = if flip == 0 { "MAIN" } else { "OUTPUT" };
    if light {
        for (name, bound) in [
            ("opLevel", 2),
            ("opSmart", 1),
            ("opShadow", 1),
            ("opProtect", 1),
            ("opContrast", 1),
            ("opHDR", 1),
        ] {
            writeln!(
                file,
                "//!PARAM {name}\n//!TYPE DYNAMIC float\n//!MINIMUM 0.0\n//!MAXIMUM {bound}.0\n1.0\n"
            )?;
        }
    }
    writeln!(
        file,
        "//!HOOK {stage}\n//!BIND HOOKED\n//!DESC Open Player picture"
    )?;
    if filtering {
        writeln!(file, "{FILTER}")?;
    }
    if light {
        writeln!(file, "{BOOST}")?;
    }
    writeln!(file, "vec4 hook() {{\n    vec2 p = HOOKED_pos;")?;
    if flip != 0 {
        // Reflect in display coordinates even when the texture is rotated.
        let axis = if flip == 1 { "1.0,0.0" } else { "0.0,1.0" };
        writeln!(
            file,
            "    vec2 axis = HOOKED_rot * vec2({axis});\n    p -= 2.0 * axis * dot(p - vec2(0.5), axis);"
        )?;
    }
    if filtering {
        // The four symmetric offsets are invariant under right-angle rotation.
        writeln!(
            file,
            r#"    vec4 c = HOOKED_tex(p);
    vec2 dx = vec2(HOOKED_pt.x,0.0);
    vec2 dy = vec2(0.0,HOOKED_pt.y);
    vec3 mean = (HOOKED_tex(p-dx).rgb + HOOKED_tex(p+dx).rgb
               + HOOKED_tex(p-dy).rgb + HOOKED_tex(p+dy).rgb) * 0.25;
    c.rgb = opPicture(c.rgb, mean, {noise}, {detail});"#
        )?;
    } else {
        writeln!(file, "    vec4 c = HOOKED_tex(p);")?;
    }
    if light {
        writeln!(
            file,
            "    c.rgb = opBoost(c.rgb,opLevel,vec4(opSmart,opShadow,opProtect,opContrast),opHDR);"
        )?;
    }
    writeln!(file, "    return c;\n}}")?;
    file.flush()?;
    Ok(Some(file))
}

#[test]
fn picture_controls_are_optional_bounded_and_ephemeral() {
    assert!(shader(0, 0, 0, false).unwrap().is_none());
    for (noise, detail, levels) in [
        (1, 0, "0.32, 0.0"),
        (0, 2, "0.0, 0.54"),
        (3, 3, "0.82, 0.86"),
    ] {
        let file = shader(noise, detail, 0, false).unwrap().unwrap();
        let path = file.path().to_path_buf();
        let text = std::fs::read_to_string(&path).unwrap();
        assert_eq!(text.matches("//!HOOK").count(), 1);
        assert!(text.contains(levels));
        assert!(!text.contains("vec2 axis"));
        drop(file);
        assert!(!path.exists());
    }
}

#[test]
fn mirror_keeps_one_pass_and_avoids_unused_neighbour_reads() {
    for (flip, axis) in [(1, "vec2(1.0,0.0)"), (2, "vec2(0.0,1.0)")] {
        for noise in [0, 1] {
            let file = shader(noise, 0, flip, false).unwrap().unwrap();
            let text = std::fs::read_to_string(file.path()).unwrap();
            assert!(text.contains(&format!("HOOKED_rot * {axis}")));
            assert_eq!(text.matches("//!HOOK OUTPUT").count(), 1);
            assert_eq!(
                text.matches("HOOKED_tex(").count(),
                if noise == 0 { 1 } else { 5 }
            );
            assert_eq!(text.contains("opPicture("), noise > 0);
        }
    }
}
