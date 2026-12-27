use rook_dom::{Document, Styles};
use rook_layout::{build, raster};
#[test]
fn values_are_native_and_passwords_never_enter_retained_text() {
    let d=Document::parse("<input id=x value=Visible><input type=password value=Secret><textarea>Line one\nLine two</textarea><select><option>A</option><option selected>B</option></select>").unwrap();
    let scene = build(&d, &mut Styles::default()).unwrap();
    assert_eq!(scene.widgets.len(), 4);
    let text = scene
        .text
        .iter()
        .map(|t| t.text.as_str())
        .collect::<String>();
    assert!(text.contains("Visible") && text.contains("••••••") && text.contains('B'));
    assert!(!text.contains("Secret"));
    assert!(scene.text.iter().all(|t| t.clip.is_some()));
}
#[test]
fn live_value_and_checked_mutations_rebuild_the_native_scene() {
    let mut d = Document::parse("<input id=x value=Before><input id=c type=checkbox>").unwrap();
    let mut styles = Styles::default();
    let x = d.query(0, "#x").unwrap()[0];
    let c = d.query(0, "#c").unwrap()[0];
    let a = build(&d, &mut styles).unwrap();
    assert!(!a.widgets[1].checked);
    d.set_value(x, "After").unwrap();
    d.set_checked(c, true).unwrap();
    let b = build(&d, &mut styles).unwrap();
    assert!(b.widgets[1].checked);
    assert!(b.text.iter().any(|t| t.text == "After"));
    assert!(!b.text.iter().any(|t| t.text == "Before"));
}
#[test]
fn hidden_and_unsupported_widgets_do_not_masquerade_as_rendered_text() {
    let d = Document::parse("<input type=hidden value=Secret><input value=Visible>").unwrap();
    let s = build(&d, &mut Styles::default()).unwrap();
    assert_eq!(s.widgets.len(), 1);
    for html in [
        "<input type=file>",
        "<input type=date>",
        "<select multiple><option>A</option></select>",
    ] {
        let d = Document::parse(html).unwrap();
        assert!(build(&d, &mut Styles::default()).is_err());
    }
}
#[test]
fn large_widget_values_fail_their_own_budget() {
    let mut d = Document::parse("<input id=x>").unwrap();
    let x = d.query(0, "#x").unwrap()[0];
    d.set_value(x, &"A".repeat(4097)).unwrap();
    assert!(
        build(&d, &mut Styles::default())
            .unwrap_err()
            .contains("form widget text budget")
    );
}
#[test]
fn native_frame_and_clipped_text_produce_real_png_pixels() {
    let d=Document::parse("<style>body{margin:0}input{display:block;width:100px;height:30px;padding:0;color:blue}</style><input value=Hello>").unwrap();
    let mut st = Styles::default();
    let scene = build(&d, &mut st).unwrap();
    let png = raster::render(&scene, &d, &mut st).unwrap();
    let image = rook_image::decode(&png, "image/png").unwrap();
    assert_eq!(&image.rgba[..4], &[100, 110, 122, 255]);
    let at = (40 * image.width as usize + 10) * 4;
    assert_eq!(&image.rgba[at..at + 4], &[255, 255, 255, 255]);
}
