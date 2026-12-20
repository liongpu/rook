//! Static IDL names shared by normal initialization and the build-only image.
pub fn names() -> Vec<&'static str> {
    let mut names = rook_css::property_names();
    names.extend([
        "margin",
        "padding",
        "border-color",
        "font",
        "font-variant",
        "font-synthesis",
        "overflow",
        "flex",
        "flex-flow",
        "gap",
        "list-style",
    ]);
    names
}
