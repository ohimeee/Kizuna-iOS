//! Dark "Panel background" for the web manga reader: the white space around and between the panels turns
//! as dark as the reader, while the art and the speech bubbles keep their own white.
//!
//! What counts as a gap is white that reaches the left or right edge of the page. A bubble or a
//! white shirt is cut off from it by its outline, so it's left alone. Lettering that sits straight
//! on the gap would vanish, so that turns light.

use image::RgbImage;

/// The reader's own dark (`.reader` in the manga reader page), so the gaps blend into it.
const DARK: f32 = 17.0;
/// Turned lettering: soft white, easier on the eyes than 255.
const INK: f32 = 230.0;
/// The darkest value (of a pixel's three channels) that is still page white; scans are rarely 255.
const WHITE: u8 = 236;

/// A stretch of pixels in one row; `set` is its group after `Groups::find`.
struct Run {
    y: u32,
    x0: u32,
    /// Last pixel, included.
    x1: u32,
}

/// Runs of `on` pixels joined into connected areas, a row at a time (a webtoon page can be 15,000 px
/// tall, so no list of single pixels).
struct Groups {
    runs: Vec<Run>,
    parent: Vec<u32>,
}

impl Groups {
    fn new(on: &[bool], w: usize, h: usize, diagonal: bool) -> Self {
        let mut g = Groups { runs: Vec::new(), parent: Vec::new() };
        let reach = u32::from(diagonal);
        let (mut above, mut here) = (0, 0);
        for y in 0..h {
            let row = &on[y * w..(y + 1) * w];
            let mut x = 0;
            while x < w {
                if !row[x] {
                    x += 1;
                    continue;
                }
                let x0 = x;
                while x < w && row[x] {
                    x += 1;
                }
                g.parent.push(g.runs.len() as u32);
                g.runs.push(Run { y: y as u32, x0: x0 as u32, x1: x as u32 - 1 });
            }
            // Join with the row above: both lists run left to right.
            let (mut a, mut b) = (above, here);
            while a < here && b < g.runs.len() {
                let (ra, rb) = (&g.runs[a], &g.runs[b]);
                let (a_end, b_end) = (ra.x1, rb.x1);
                if ra.x0 <= rb.x1 + reach && rb.x0 <= ra.x1 + reach {
                    g.join(a as u32, b as u32);
                }
                if a_end < b_end { a += 1 } else { b += 1 }
            }
            above = here;
            here = g.runs.len();
        }
        g
    }

    fn find(&mut self, mut i: u32) -> u32 {
        while self.parent[i as usize] != i {
            let up = self.parent[self.parent[i as usize] as usize];
            self.parent[i as usize] = up;
            i = up;
        }
        i
    }

    fn join(&mut self, a: u32, b: u32) {
        let (a, b) = (self.find(a), self.find(b));
        if a != b {
            self.parent[a.max(b) as usize] = a.min(b);
        }
    }
}

fn darkest(p: [u8; 3]) -> u8 {
    p[0].min(p[1]).min(p[2])
}

/// `mask` shrunk (`keep_all`) or grown by `r` pixels each way; outside the page counts as set.
fn spread(mask: &[bool], w: usize, h: usize, r: usize, keep_all: bool) -> Vec<bool> {
    // Shrinking is growing the unset part.
    let hit = !keep_all;
    let mut rows = vec![!hit; w * h];
    for y in 0..h {
        let (from, to) = (&mask[y * w..(y + 1) * w], &mut rows[y * w..(y + 1) * w]);
        for x in 0..w {
            if from[x] == hit {
                to[x.saturating_sub(r)..(x + r + 1).min(w)].fill(hit);
            }
        }
    }
    let mut out = vec![!hit; w * h];
    let mut last = vec![usize::MAX; w]; // the nearest hit row at or above, per column
    for y in 0..h + r {
        if y < h {
            for x in 0..w {
                if rows[y * w + x] == hit {
                    last[x] = y;
                }
            }
        }
        // Row y - r is settled once rows up to y are known.
        if y >= r {
            let to = y - r;
            for x in 0..w {
                if last[x] != usize::MAX && last[x] + r >= to {
                    out[to * w + x] = hit;
                }
            }
        }
    }
    out
}

/// Turns the page's gaps dark. False when there are none (full-colour art to the edges): the page is
/// then unchanged.
pub fn darken(img: &mut RgbImage) -> bool {
    let (w, h) = (img.width() as usize, img.height() as usize);
    if w < 64 || h < 8 {
        return false;
    }
    let white: Vec<bool> = img.pixels().map(|p| darkest(p.0) >= WHITE).collect();
    // White with some room around it: a hairline break in a bubble's outline doesn't let it in.
    let room = (w / 350).clamp(1, 5);
    let open = spread(&white, w, h, room, true);

    let mut areas = Groups::new(&open, w, h, false);
    let count = areas.runs.len();
    // Per area: rows where it touches a side of the page, sharp ends, soft ends.
    let mut stats = vec![(0u32, 0u32, 0u32); count];
    let far = room + 4;
    let raw = img.as_raw();
    // Something clearly darker close by, in any direction (panel lines are often a little slanted).
    let line_near = |x: usize, y: usize| {
        (y.saturating_sub(far)..(y + far + 1).min(h)).any(|ny| {
            let row = &raw[(ny * w + x.saturating_sub(far)) * 3..(ny * w + (x + far + 1).min(w)) * 3];
            row.chunks_exact(3).any(|c| darkest([c[0], c[1], c[2]]) < 190)
        })
    };
    for i in 0..count {
        let root = areas.find(i as u32) as usize;
        let Run { y, x0, x1 } = areas.runs[i];
        let (y, x0, x1) = (y as usize, x0 as usize, x1 as usize);
        let s = &mut stats[root];
        if x0 == 0 || x1 == w - 1 {
            s.0 += 1;
        }
        // A gap ends at a line or at art. White that fades out is a glow or a sky inside a picture.
        for end in [Some(x0).filter(|x| *x > 0), Some(x1).filter(|x| *x < w - 1)].into_iter().flatten() {
            if line_near(end, y) { s.1 += 1 } else { s.2 += 1 }
        }
    }
    let tall = (w / 60).max(6) as u32;
    let is_gap = |s: &(u32, u32, u32)| s.0 >= tall && s.2 * 5 <= (s.1 + s.2) * 2;
    if !stats.iter().any(is_gap) {
        return false;
    }
    let mut gap = vec![false; w * h];
    for i in 0..count {
        if is_gap(&stats[areas.find(i as u32) as usize]) {
            let r = &areas.runs[i];
            gap[r.y as usize * w + r.x0 as usize..=r.y as usize * w + r.x1 as usize].fill(true);
        }
    }
    drop(areas);
    // Back out to the white right up to the lines.
    let near = spread(&gap, w, h, room + 1, false);
    for i in 0..w * h {
        gap[i] = near[i] && white[i];
    }
    drop(near);
    creep(&mut gap, &white, w, h, (w / 70).max(4));

    let turned = lettering(img, &mut gap, &white, w, h);
    let edge = spread(&gap, w, h, 2, false);
    let before = img.clone();
    let source = before.as_raw();
    for y in 0..h {
        for x in 0..w {
            let i = y * w + x;
            let p = &mut img.get_pixel_mut(x as u32, y as u32).0;
            if gap[i] {
                *p = [DARK as u8; 3];
            } else if turned[i] {
                for c in p {
                    *c = (DARK + (255.0 - f32::from(*c)) * (INK - DARK) / 255.0) as u8;
                }
            } else if edge[i] {
                // Half line, half page white: take the white's share out, or lines get a pale rim.
                let mut line = 255u8;
                for ny in y.saturating_sub(2)..(y + 3).min(h) {
                    for nx in x.saturating_sub(2)..(x + 3).min(w) {
                        let j = (ny * w + nx) * 3;
                        line = line.min(darkest([source[j], source[j + 1], source[j + 2]]));
                    }
                }
                let share = f32::from(darkest(*p) - line) / f32::from(255 - line).max(1.0);
                for c in p {
                    *c = (f32::from(*c) - share * (255.0 - DARK)).max(0.0) as u8;
                }
            }
        }
    }
    true
}

/// Lets the gap run on into the white it touches, `steps` pixels at most: into the notches of a spiky
/// outline, but not far through a break in one.
fn creep(gap: &mut [bool], white: &[bool], w: usize, h: usize, steps: usize) {
    let beside = |i: usize| {
        let (x, y) = (i % w, i / w);
        [(x > 0).then(|| i - 1), (x + 1 < w).then_some(i + 1), (y > 0).then(|| i - w), (y + 1 < h).then_some(i + w)].into_iter().flatten()
    };
    let mut rim: Vec<usize> = (0..w * h).filter(|&i| gap[i] && beside(i).any(|j| white[j] && !gap[j])).collect();
    for _ in 0..steps {
        let mut next = Vec::new();
        for i in rim {
            for j in beside(i) {
                if white[j] && !gap[j] {
                    gap[j] = true;
                    next.push(j);
                }
            }
        }
        rim = next;
    }
}

/// Lettering drawn straight on the gaps: small dark marks, and big black sound effects. Not panels,
/// bubbles or colourful bits. Letters in one colour keep it, but the page white inside them ("a", "o")
/// becomes part of the gap.
fn lettering(img: &RgbImage, gap: &mut [bool], white: &[bool], w: usize, h: usize) -> Vec<bool> {
    let art: Vec<bool> = gap.iter().map(|g| !g).collect();
    let mut marks = Groups::new(&art, w, h, true);
    #[derive(Clone, Copy)]
    struct Mark {
        x0: u32,
        x1: u32,
        y0: u32,
        y1: u32,
        area: u32,
        dark: u32,
        light: u32,
        colour: u32,
    }
    let mut seen = vec![Mark { x0: u32::MAX, x1: 0, y0: u32::MAX, y1: 0, area: 0, dark: 0, light: 0, colour: 0 }; marks.runs.len()];
    for i in 0..marks.runs.len() {
        let root = marks.find(i as u32) as usize;
        let Run { y, x0, x1 } = marks.runs[i];
        let m = &mut seen[root];
        m.x0 = m.x0.min(x0);
        m.x1 = m.x1.max(x1);
        m.y0 = m.y0.min(y);
        m.y1 = m.y1.max(y);
        m.area += x1 - x0 + 1;
        for x in x0..=x1 {
            let p = img.get_pixel(x, y).0;
            let (lo, hi) = (darkest(p), p[0].max(p[1]).max(p[2]));
            m.dark += u32::from(hi < 90);
            m.light += u32::from(lo > 200);
            m.colour += u32::from(hi - lo > 40);
        }
    }
    let wide = w as u32;
    let is_lettering = |m: &Mark| {
        if m.area == 0 || m.x0 == 0 || m.y0 == 0 || m.x1 as usize == w - 1 || m.y1 as usize == h - 1 {
            return false;
        }
        let (bw, bh) = (m.x1 - m.x0 + 1, m.y1 - m.y0 + 1);
        if m.colour * 8 > m.area {
            return false;
        }
        // Small print is often thin and grey, with hardly a dark pixel, so any small mark counts.
        // More white inside than an "O" has: a small bubble.
        let small = bw * 8 <= wide && bh * 8 <= wide && m.light * 20 < m.area * 13;
        let effect = bw * 10 <= wide * 7 && bh * 2 <= wide && m.light * 6 < m.area && m.dark * 10 > m.area * 6 && u64::from(m.area) * 5 < u64::from(bw) * u64::from(bh) * 3;
        small || effect
    };
    // Coloured letters: small enough, not mostly white (a bubble), and one colour all over (a small
    // drawing isn't). First the average colour of each, then how much of it is close to that.
    let maybe_coloured = |m: &Mark| {
        m.area > 0
            && m.x0 > 0
            && m.y0 > 0
            && (m.x1 as usize) < w - 1
            && (m.y1 as usize) < h - 1
            && (m.x1 - m.x0 + 1) * 10 <= wide * 7
            && (m.y1 - m.y0 + 1) * 2 <= wide
            && m.light * 20 < m.area * 11
            && !is_lettering(m)
    };
    let mut colours: std::collections::HashMap<u32, ([u64; 3], u64, u64)> = std::collections::HashMap::new();
    for second in [false, true] {
        for i in 0..marks.runs.len() {
            let root = marks.find(i as u32);
            if !maybe_coloured(&seen[root as usize]) {
                continue;
            }
            let Run { y, x0, x1 } = marks.runs[i];
            let (sum, count, close) = colours.entry(root).or_default();
            for x in x0..=x1 {
                let p = img.get_pixel(x, y).0;
                // Not the white inside, the pale pixels along the edges, or a black outline.
                if darkest(p) > 150 || p[0].max(p[1]).max(p[2]) < 70 {
                    continue;
                }
                if second {
                    let off = |c: usize| (sum[c] / (*count).max(1)).abs_diff(u64::from(p[c]));
                    *close += u64::from(off(0) < 45 && off(1) < 45 && off(2) < 45);
                } else {
                    (0..3).for_each(|c| sum[c] += u64::from(p[c]));
                    *count += 1;
                }
            }
        }
    }
    // Specks a JPEG leaves around letters: a few pixels, none of them dark.
    let speck = (wide / 150).max(3);
    let is_speck = |m: &Mark| m.area > 0 && m.dark == 0 && m.colour == 0 && m.x1 - m.x0 < speck && m.y1 - m.y0 < speck;
    for i in 0..marks.runs.len() {
        let root = marks.find(i as u32);
        if is_speck(&seen[root as usize]) {
            let r = &marks.runs[i];
            gap[r.y as usize * w + r.x0 as usize..=r.y as usize * w + r.x1 as usize].fill(true);
        } else if colours.get(&root).is_some_and(|(_, count, close)| *count > 0 && close * 10 >= count * 8) {
            let Run { y, x0, x1 } = marks.runs[i];
            for j in y as usize * w + x0 as usize..=y as usize * w + x1 as usize {
                gap[j] |= white[j];
            }
        }
    }
    let mut out = vec![false; w * h];
    for i in 0..marks.runs.len() {
        if is_lettering(&seen[marks.find(i as u32) as usize]) {
            let r = &marks.runs[i];
            out[r.y as usize * w + r.x0 as usize..=r.y as usize * w + r.x1 as usize].fill(true);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgb;

    const W: u32 = 400;

    fn page(h: u32) -> RgbImage {
        RgbImage::from_pixel(W, h, Rgb([255; 3]))
    }
    fn block(img: &mut RgbImage, x: u32, y: u32, w: u32, h: u32, c: [u8; 3]) {
        for yy in y..y + h {
            for xx in x..x + w {
                img.put_pixel(xx, yy, Rgb(c));
            }
        }
    }
    fn ring(img: &mut RgbImage, cx: i32, cy: i32, r: i32, thick: i32) {
        for y in cy - r..=cy + r {
            for x in cx - r..=cx + r {
                let d = (x - cx) * (x - cx) + (y - cy) * (y - cy);
                if d <= r * r && d >= (r - thick) * (r - thick) {
                    img.put_pixel(x as u32, y as u32, Rgb([0; 3]));
                }
            }
        }
    }

    #[test]
    fn gaps_turn_dark_and_art_stays() {
        let mut img = page(600);
        block(&mut img, 40, 100, 320, 200, [180, 60, 40]);
        block(&mut img, 100, 150, 60, 60, [255; 3]); // white inside the panel
        assert!(darken(&mut img));
        assert_eq!(img.get_pixel(5, 5).0, [17; 3]);
        assert_eq!(img.get_pixel(200, 400).0, [17; 3]);
        assert_eq!(img.get_pixel(200, 250).0, [180, 60, 40]);
        assert_eq!(img.get_pixel(130, 180).0, [255; 3], "white in the art stays");
    }

    #[test]
    fn a_bubble_in_the_gap_keeps_its_white_and_its_words() {
        let mut img = page(500);
        ring(&mut img, 200, 250, 120, 5);
        block(&mut img, 180, 240, 40, 10, [0; 3]); // words
        assert!(darken(&mut img));
        assert_eq!(img.get_pixel(20, 250).0, [17; 3]);
        assert_eq!(img.get_pixel(200, 200).0, [255; 3]);
        assert_eq!(img.get_pixel(200, 245).0, [0; 3]);
    }

    #[test]
    fn a_hairline_break_does_not_let_the_dark_in() {
        let mut img = page(500);
        ring(&mut img, 200, 250, 120, 5);
        block(&mut img, 200, 130, 2, 6, [255; 3]);
        assert!(darken(&mut img));
        assert_eq!(img.get_pixel(200, 200).0, [255; 3]);
    }

    #[test]
    fn words_on_the_gap_turn_light() {
        let mut img = page(300);
        block(&mut img, 200, 100, 6, 20, [0; 3]);
        assert!(darken(&mut img));
        assert!(img.get_pixel(202, 110).0[0] > 200);
    }

    #[test]
    fn holes_in_coloured_letters_go_dark_but_small_bubbles_and_drawings_keep_their_white() {
        let mut img = page(400);
        block(&mut img, 100, 100, 40, 40, [200, 30, 30]); // a red "o"
        block(&mut img, 114, 114, 12, 12, [255; 3]);
        ring(&mut img, 200, 120, 22, 3); // a small bubble
        block(&mut img, 280, 100, 40, 20, [200, 30, 30]); // a drawing in two colours
        block(&mut img, 280, 120, 40, 20, [30, 60, 200]);
        block(&mut img, 294, 112, 12, 12, [255; 3]);
        assert!(darken(&mut img));
        assert_eq!(img.get_pixel(120, 120).0, [17; 3], "inside the letter");
        assert_eq!(img.get_pixel(105, 105).0, [200, 30, 30], "the letter keeps its colour");
        assert_eq!(img.get_pixel(200, 120).0, [255; 3], "the bubble");
        assert_eq!(img.get_pixel(300, 118).0, [255; 3], "the drawing");
    }

    #[test]
    fn thin_grey_print_turns_light_too() {
        let mut img = page(300);
        block(&mut img, 200, 100, 3, 14, [150; 3]);
        assert!(darken(&mut img));
        assert!(img.get_pixel(201, 107).0[0] > 90, "{:?}", img.get_pixel(201, 107));
    }

    #[test]
    fn full_page_art_and_a_glow_at_the_side_are_left_alone() {
        let mut art = RgbImage::from_fn(W, 600, |x, y| Rgb([(x / 2) as u8, 90, (y / 4) as u8]));
        assert!(!darken(&mut art));
        // White at the left edge that fades into blue.
        let mut glow = RgbImage::from_fn(W, 600, |x, _| {
            let v = 255u32.saturating_sub(x.saturating_sub(60)).max(30) as u8;
            Rgb([v, v, v.max(120)])
        });
        let before = glow.clone();
        assert!(!darken(&mut glow));
        assert!(glow == before);
    }

    #[test]
    fn a_blank_slice_is_all_gap() {
        let mut img = page(50);
        assert!(darken(&mut img));
        assert!(img.pixels().all(|p| p.0 == [17; 3]));
    }
}
