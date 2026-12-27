use rook_protocol::read_frame;
use std::io::Cursor;

#[test]
fn bounded_frames_require_newlines_and_never_resynchronize_oversized_input() {
    let mut input = Cursor::new(b"{}\n[]\n");
    assert_eq!(read_frame(&mut input, 3).unwrap(), Some(b"{}\n".to_vec()));
    assert_eq!(read_frame(&mut input, 3).unwrap(), Some(b"[]\n".to_vec()));
    assert_eq!(read_frame(&mut input, 3).unwrap(), None);
    assert!(
        read_frame(&mut Cursor::new(b"{}"), 3)
            .unwrap_err()
            .contains("unterminated")
    );
    assert!(
        read_frame(&mut Cursor::new(b"1234\n{}\n"), 3)
            .unwrap_err()
            .contains("size limit")
    );
}

#[test]
fn form_navigation_rejects_arbitrary_methods_headers_and_oversize_bodies() {
    use rook_protocol::{FormSubmission, MAX_FORM_BODY_BYTES};
    for (method, content_type, body) in [
        ("GET", "", ""),
        ("POST", "application/x-www-form-urlencoded", "a=b"),
        ("POST", "text/plain", "a=b\r\n"),
        ("POST", "multipart/form-data; boundary=Rook123-", "body"),
    ] {
        assert!(
            FormSubmission {
                method: method.into(),
                content_type: content_type.into(),
                body: body.into(),
                wire_body: None
            }
            .validate()
            .is_ok()
        );
    }
    for (method, content_type, body) in [
        ("DELETE", "", ""),
        ("GET", "text/plain", "x"),
        ("POST", "text/plain\r\nX-Injected: yes", "x"),
        ("POST", "application/json", "{}"),
        (
            "POST",
            "multipart/form-data; boundary=invalid boundary",
            "x",
        ),
    ] {
        assert!(
            FormSubmission {
                method: method.into(),
                content_type: content_type.into(),
                body: body.into(),
                wire_body: None
            }
            .validate()
            .is_err()
        );
    }
    assert!(
        FormSubmission {
            method: "POST".into(),
            content_type: "text/plain".into(),
            body: "x".repeat(MAX_FORM_BODY_BYTES + 1),
            wire_body: None
        }
        .validate()
        .is_err()
    );
}

#[test]
fn byte_form_bodies_are_unambiguous_bounded_and_cannot_change_get_authority() {
    use rook_protocol::{FormSubmission, MAX_FORM_BODY_BYTES};
    let mut form = FormSubmission {
        method: "POST".into(),
        content_type: "text/plain".into(),
        body: String::new(),
        wire_body: Some(vec![0xe9]),
    };
    assert!(form.validate().is_ok());
    assert_eq!(form.body_bytes(), &[0xe9]);
    form.body = "ambiguous".into();
    assert!(form.validate().is_err());
    form.body.clear();
    form.wire_body = Some(vec![0; MAX_FORM_BODY_BYTES + 1]);
    assert!(form.validate().is_err());
    form.wire_body = Some(vec![0xe9]);
    form.method = "GET".into();
    form.content_type.clear();
    assert!(form.validate().is_err());
}
