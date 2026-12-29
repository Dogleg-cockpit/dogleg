//! The tray icon, drawn here so there is no picture file to keep.
const SIZE: usize = 32;

/// How inked the point is: the letter D and two corner brackets.
fn ink(x: f32, y: f32) -> bool {
    let (dx, dy) = (x - 12.5, (y - 16.) / 1.05);
    let round = |r: f32| dx >= 0. && dx * dx + dy * dy <= r * r;
    let letter = (round(9.) && !round(5.6)) || ((9.2..=12.5).contains(&x) && (y - 16.).abs() <= 9.4);
    let corner = |x: f32, y: f32| (2.5..=9.).contains(&x) && (2.5..=9.).contains(&y) && (x <= 4.2 || y <= 4.2);
    letter || corner(x, y) || corner(32. - x, 32. - y)
}
/// The picture as Windows keeps it inside an icon: header, pixels, mask.
/// `dot` marks the corner when there is something to say.
pub fn picture(dot: Option<[u8; 3]>) -> Vec<u8> {
    let mut out = vec![];
    out.extend(40u32.to_le_bytes());
    out.extend((SIZE as i32).to_le_bytes());
    out.extend((SIZE as i32 * 2).to_le_bytes());
    out.extend(1u16.to_le_bytes());
    out.extend(32u16.to_le_bytes());
    out.extend([0; 24]);
    for y in (0..SIZE).rev() {
        for x in 0..SIZE {
            let mut n = 0;
            for (a, b) in [(0.25, 0.25), (0.75, 0.25), (0.25, 0.75), (0.75, 0.75)] {
                n += ink(x as f32 + a, y as f32 + b) as u32;
            }
            let mix = |ground: u32, line: u32| ((ground * (4 - n) + line * n) / 4) as u8;
            let mut rgb = [mix(8, 94), mix(18, 214), mix(28, 240)];
            if let Some(color) = dot {
                let far = (x as f32 - 24.).hypot(y as f32 - 24.);
                if far <= 6. {
                    rgb = color;
                } else if far <= 7.5 {
                    rgb = [8, 18, 28];
                }
            }
            out.extend([rgb[2], rgb[1], rgb[0], 255]);
        }
    }
    out.extend([0; SIZE * SIZE / 8]);
    out
}
/// The same picture as an .ico file, for the shortcuts.
pub fn file() -> Vec<u8> {
    let picture = picture(None);
    let mut out = vec![0, 0, 1, 0, 1, 0, SIZE as u8, SIZE as u8, 0, 0, 1, 0, 32, 0];
    out.extend((picture.len() as u32).to_le_bytes());
    out.extend(22u32.to_le_bytes());
    out.extend(picture);
    out
}
