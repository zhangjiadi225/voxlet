use image::{Rgba, RgbaImage};
use serde_json::{json, Value};
use voxlet_compiler::{
    entity::{Representation, SourceMap},
    pipelines::sprite::regions::{Group, Match, Options},
};

fn sheet() -> RgbaImage {
    let mut s = RgbaImage::from_pixel(36, 8, Rgba([17, 89, 55, 0]));
    for i in 0..3 {
        let x = i * 12 + i;
        s.put_pixel(x + 1, 2, Rgba([137, 110, 17, 128]));
        s.put_pixel(x + 2, 2, Rgba([200, 90, 17, 255]));
        s.put_pixel(x + 1, 3, Rgba([73, 111, 44, 5]));
        for y in [5, 7] {
            if i != 1 || y != 7 {
                s.put_pixel(x + 4, y, Rgba([100, 200, 17, 255]));
            }
        }
    }
    s
}

fn confirm(input: &RgbaImage) -> Value {
    let options = Options {
        grid: [3, 1],
        ..Default::default()
    };
    let scan = options.analyze(input).unwrap();
    json!({"grid":[3,1],"confirm":{"source_id":scan.source_id,"entity_id":"meter","rep":"side",
        "clip":{"action":"drift","edges_ms":[0,90,210,350],"looped":true},
        "parts":[
        {"part":"base","role":"frame","regions":[[1],[1],[1]],"pivots":[[1,2],[2,2],[3,2]]},
        {"part":"top","role":"dot","parent":"base","regions":[[2],[2],[2]],"pivots":[[4,5],[5,5],[6,5]]},
        {"part":"low","role":"dot","parent":"base","regions":[[3],[],[3]],"pivots":[[4,7],[5,7],[6,7]]}
    ]}})
}

fn options(v: Value) -> Options {
    serde_json::from_value(v).unwrap()
}

#[test]
fn exact_translations_are_evidence_and_duplicates_stay_ambiguous() {
    let input = sheet();
    let mut opt = Options {
        grid: [3, 1],
        ..Default::default()
    };
    let result = opt.analyze(&input).unwrap();
    assert!(result.candidate.is_none());
    let frames = &result.frames;
    assert_eq!(frames[0].regions[0].bounds, [1, 2, 2, 2]);
    assert_eq!(frames[0].regions[0].runs, [[2, 1, 3], [3, 1, 2]]);
    assert!(matches!(
        frames[1].regions[0].previous,
        Match::UniqueTranslation {
            region: 1,
            delta_px: [1, 0]
        }
    ));
    assert!(matches!(
        frames[1].regions[1].previous,
        Match::Ambiguous {
            prior_count: 2,
            current_count: 1
        }
    ));
    assert!(matches!(
        frames[2].regions[2].previous,
        Match::Ambiguous {
            prior_count: 1,
            current_count: 2
        }
    ));
    opt.group = Group::Rgba;
    let separated = opt.analyze(&input).unwrap();
    assert_eq!(separated.frames[0].regions.len(), 5);
    assert_ne!(separated.source_id, result.source_id);
}

#[test]
fn confirmation_reconstructs_only_visible_pixels_and_uses_confirmed_pivot_motion() {
    let input = sheet();
    let doc = options(confirm(&input))
        .analyze(&input)
        .unwrap()
        .candidate
        .unwrap();
    assert!(doc.parts["low"].side.is_none());
    let Representation::Pixels(art) = &doc.representations["side"] else {
        panic!()
    };
    assert!(art.observed.as_ref().unwrap().regions["low"][1].is_empty());
    assert_eq!(art.layers[0].frames.len(), 1);
    let out = doc.encode("side").unwrap().decode().unwrap();
    let SourceMap::Pixels { frames } = out.locations else {
        panic!()
    };
    assert_eq!(frames.len(), 5);
    assert_eq!(frames[2].parts["base"].pivot, [2., 2.]);
    assert_eq!(frames[2].parts["top"].pivot, [5., 5.]);
    assert_eq!(frames[2].parts["low"].visible, 0);
    assert_eq!(frames[3].parts["low"].visible, 1);
    assert_eq!(frames[1].image_id, frames[4].image_id);
    assert_ne!(frames[1].image_id, frames[2].image_id);
    let card = &out.bundle.cards[0];
    let pixels = card.decode_true_color_frame_rgba(2).unwrap();
    assert_eq!(
        &pixels[4 * (2 * 12 + 2)..4 * (2 * 12 + 3)],
        &[137, 110, 17, 128]
    );
    assert_eq!(
        &pixels[4 * (3 * 12 + 2)..4 * (3 * 12 + 3)],
        &[73, 111, 44, 5]
    );
}

#[test]
fn reject_incomplete_duplicate_and_stale_attribution() {
    let mut source = sheet();
    let request = confirm(&source);
    let mut missing = request.clone();
    missing["confirm"]["parts"][2]["regions"][0] = json!([]);
    assert!(options(missing)
        .analyze(&source)
        .unwrap_err()
        .contains("owner"));
    let mut twice = request.clone();
    twice["confirm"]["parts"][2]["regions"][0] = json!([1]);
    assert!(options(twice)
        .analyze(&source)
        .unwrap_err()
        .contains("already assigned"));
    let mut shifted = request.clone();
    shifted["grid"] = json!([1, 3]);
    assert!(options(shifted).analyze(&source).is_err());
    source.put_pixel(1, 2, Rgba([120, 110, 17, 128]));
    assert!(options(request)
        .analyze(&source)
        .unwrap_err()
        .contains("stale"));
}

#[test]
fn full_color_static_source_uses_multiple_bytes_without_losing_color_or_alpha() {
    let image = RgbaImage::from_fn(24, 24, |x, y| {
        Rgba([x as u8, y as u8, 100, (1 + x + 3 * y) as u8])
    });
    let settings = Options::default();
    let scan = settings.analyze(&image).unwrap();
    let hex: String = image.as_raw().iter().map(|c| format!("{c:02x}")).collect();
    let opt = options(
        json!({"confirm":{"entity_id":"swatch","rep":"front","source_id":scan.source_id,
        "parts":[{"part":"panel","role":"sample","regions":[[1]]}]}}),
    );
    let doc = opt.from_hex([24, 24], &hex).unwrap().candidate.unwrap();
    assert!(doc.actions.is_empty());
    let Representation::Pixels(art) = &doc.representations["front"] else {
        panic!()
    };
    assert_eq!(art.palette.len(), 576);
    assert_eq!(art.glyph_width(), 3);
    assert_eq!(
        doc.encode("front").unwrap().decode().unwrap().bundle.cards[0]
            .decode_true_color_frame_rgba(0)
            .unwrap(),
        *image.as_raw()
    );
    assert!(settings.from_hex([1, 1], "ñ000000").is_err());
    assert!(settings.from_hex([u32::MAX, 1], "").is_err());
}
