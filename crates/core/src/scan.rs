//! What a QR says, to add what it is of: a device of the maker or a hub.

/// The number of a device, or the link of a hub, in the text of a QR.
pub fn in_qr(text: &str) -> Option<String> {
    let text = text.trim();
    if text.starts_with("camgrove://") { Some(text.to_owned()) } else { camgrove_baichuan::uid_in(text) }
}

/// The same, in a picture: how light each point is, in rows of `row` bytes.
#[cfg(feature = "scan")]
pub fn find_qr(light: &[u8], width: usize, height: usize, row: usize) -> Option<String> {
    if width < 21 || height < 21 || row < width || light.len() < row.checked_mul(height - 1)?.checked_add(width)? {
        return None;
    }
    let mut picture = rqrr::PreparedImage::prepare_from_greyscale(width, height, |x, y| light[y * row + x]);
    picture.detect_grids().iter().find_map(|g| in_qr(&g.decode().ok()?.1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_one_says_it_in_its_way() {
        for text in [
            "95270000ABCDEFGH",
            "<QR><S>SERIAL0000000001</S><UID>95270000ABCDEFGH</UID></QR>",
            "{\"uid\":\"95270000ABCDEFGH\"}",
        ] {
            assert_eq!(in_qr(text).as_deref(), Some("95270000ABCDEFGH"), "{text}");
        }
        assert_eq!(in_qr("camgrove://home:9443/abc").as_deref(), Some("camgrove://home:9443/abc"));
        assert_eq!(in_qr("https://example.com/"), None);
    }

    #[cfg(feature = "scan")]
    #[test]
    fn it_is_found_in_a_picture() {
        let code = qrcode::QrCode::new("<QR><UID>95270000ABCDEFGH</UID></QR>").unwrap();
        let (side, dark) = (code.width(), code.into_colors());
        // Six points for each square, off the middle, and with something else at the end of each row.
        let (width, height, row) = (400, 300, 416);
        let mut light = vec![230; row * height];
        for y in 0..side * 6 {
            for x in 0..side * 6 {
                if dark[y / 6 * side + x / 6] == qrcode::Color::Dark {
                    light[(y + 40) * row + x + 90] = 30;
                }
            }
        }
        assert_eq!(find_qr(&light, width, height, row).as_deref(), Some("95270000ABCDEFGH"));
        assert_eq!(find_qr(&light[..1000], width, height, row), None);
        assert_eq!(find_qr(&vec![255; row * height], width, height, row), None);
    }
}
