pub const ASCII_COUNT: usize = 95;
pub const LIGATURES: [&[u8]; 5] = [b"ffi", b"ffl", b"ff", b"fi", b"fl"];
pub const TOKEN_COUNT: usize = ASCII_COUNT + LIGATURES.len();
pub const END: usize = TOKEN_COUNT;
pub const TABLE_BYTES: usize = 4 * TOKEN_COUNT * (TOKEN_COUNT + 1) * 2;

/// Printable ASCII only. Match the default f-ligatures in lookup order.
pub fn first(bytes: &[u8]) -> (usize, usize) {
    let Some(&first) = bytes.first() else {
        return (END, 0);
    };
    if first == b'f'
        && let Some((ligature, text)) = LIGATURES
            .iter()
            .enumerate()
            .find(|(_, ligature)| bytes.starts_with(ligature))
    {
        return (ASCII_COUNT + ligature, text.len());
    }
    (usize::from(first - b' '), 1)
}
