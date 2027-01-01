//! Scrittura compatta dei tracciati: ogni comando è assoluto o relativo al
//! punto precedente, come viene più corto.

use std::fmt::Write as _;
use std::ops::Range;

/// Comandi relativi di fila: chi legge li somma arrotondando, e su un tracciato
/// lungo i due lati di un confine si scosterebbero.
const MAX_RELATIVE: u32 = 32;

/// Scrive l'attributo `d`. Le coordinate sono intere, in unità dell'ultima cifra
/// decimale, così le differenze sono esatte.
pub struct Pen<'a> {
    out: &'a mut String,
    digits: usize,
    at: [i64; 2],
    start: [i64; 2],
    /// Comando che si può sottintendere.
    last: char,
    /// Comandi relativi dall'ultimo valore assoluto di ogni coordinata.
    relative: [u32; 2],
    /// Testi tra cui scegliere, riusati a ogni comando.
    texts: [String; 2],
}

impl<'a> Pen<'a> {
    pub fn new(out: &'a mut String, digits: usize) -> Self {
        Self {
            out,
            digits,
            at: [0; 2],
            start: [0; 2],
            last: 'Z',
            relative: [0; 2],
            texts: [String::new(), String::new()],
        }
    }

    /// Comincia un tracciato.
    pub fn start(&mut self, to: [i64; 2]) {
        self.write('M', &[], &[to]);
        self.start = to;
    }

    pub fn line(&mut self, to: [i64; 2]) {
        let [x, y] = self.at;
        if to[1] == y {
            self.straight('H', 0, to[0]);
        } else if to[0] == x {
            self.straight('V', 1, to[1]);
        } else {
            self.write('L', &[], &[to]);
        }
    }

    pub fn cubic(&mut self, points: [[i64; 2]; 3]) {
        self.write('C', &[], &points);
    }

    /// `shape` sono raggi, angolo e versi, già scritti.
    pub fn arc(&mut self, shape: &[String], to: [i64; 2]) {
        self.write('A', shape, &[to]);
    }

    pub fn close(&mut self) {
        self.out.push('Z');
        self.last = 'Z';
        self.at = self.start;
    }

    /// Linea orizzontale o verticale: cambia una sola coordinata.
    fn straight(&mut self, letter: char, axis: usize, to: i64) {
        self.choose(letter, axis..axis + 1, &[], [&[to], &[to - self.at[axis]]]);
        self.at[axis] = to;
    }

    fn write(&mut self, letter: char, before: &[String], points: &[[i64; 2]]) {
        let mut values = [[0; 6]; 2];
        for (i, point) in points.iter().enumerate() {
            for axis in 0..2 {
                values[0][2 * i + axis] = point[axis];
                values[1][2 * i + axis] = point[axis] - self.at[axis];
            }
        }
        let count = 2 * points.len();
        self.choose(
            letter,
            0..2,
            before,
            [&values[0][..count], &values[1][..count]],
        );
        self.at = points[points.len() - 1];
    }

    /// Aggiunge il testo più corto tra quello assoluto e quello relativo.
    fn choose(&mut self, letter: char, axes: Range<usize>, before: &[String], values: [&[i64]; 2]) {
        let mut texts = std::mem::take(&mut self.texts);
        let letters = [letter, letter.to_ascii_lowercase()];
        for ((text, letter), values) in texts.iter_mut().zip(letters).zip(values) {
            text.clear();
            // La lettera resta dopo `M`, che altrimenti vorrebbe dire linea.
            let same = letter == self.last && !letter.eq_ignore_ascii_case(&'M');
            if !same {
                text.push(letter);
            }
            // Dopo una cifra serve un separatore, a meno che il segno o il punto
            // non bastino.
            let mut dotted = same.then(|| {
                let digits = |c: char| !c.is_ascii_digit() && c != '.';
                self.out.rsplit(digits).next().unwrap_or("").contains('.')
            });
            for value in before {
                append(text, value, &mut dotted);
            }
            for &value in values {
                append(text, &decimal(value, self.digits), &mut dotted);
            }
        }
        let count = &mut self.relative[axes];
        let relative = texts[1].len() < texts[0].len() && count.iter().all(|n| *n < MAX_RELATIVE);
        for n in count {
            *n = if relative { *n + 1 } else { 0 };
        }
        self.out.push_str(&texts[usize::from(relative)]);
        self.last = letters[usize::from(relative)];
        self.texts = texts;
    }
}

fn append(text: &mut String, number: &str, dotted: &mut Option<bool>) {
    let apart = match (*dotted, number.as_bytes()[0]) {
        (None, _) | (_, b'-') | (Some(true), b'.') => false,
        (Some(_), _) => true,
    };
    if apart {
        text.push(' ');
    }
    text.push_str(number);
    *dotted = Some(number.contains('.'));
}

/// Numero decimale senza zeri superflui: `-.5`, `12`, `3.25`.
fn decimal(value: i64, digits: usize) -> String {
    let scale = 10u64.pow(digits as u32);
    let (whole, part) = (value.unsigned_abs() / scale, value.unsigned_abs() % scale);
    let mut out = String::new();
    if value < 0 {
        out.push('-');
    }
    if whole > 0 || part == 0 {
        let _ = write!(out, "{whole}");
    }
    if part > 0 {
        let _ = write!(out, ".{part:0digits$}");
        out.truncate(out.trim_end_matches('0').len());
    }
    out
}

/// Lo stesso SVG con tutti i comandi scritti per intero e in assoluto, come
/// `M10 20L30 20`: nelle prove si legge meglio.
#[cfg(test)]
pub fn absolute(svg: &str) -> String {
    let mut parts = svg.split(" d=\"");
    let mut out = parts.next().unwrap().to_owned();
    for part in parts {
        let (data, rest) = part.split_once('"').unwrap();
        let _ = write!(out, " d=\"{}\"{rest}", expand(data));
    }
    out
}

#[cfg(test)]
fn expand(data: &str) -> String {
    let mut out = String::new();
    let (mut at, mut start) = ([0.0; 2], [0.0; 2]);
    let mut rest = data;
    while let Some(letter) = rest.chars().next() {
        let end = rest[1..]
            .find(char::is_alphabetic)
            .map_or(rest.len(), |i| i + 1);
        let numbers = numbers(&rest[1..end]);
        rest = &rest[end..];
        let upper = letter.to_ascii_uppercase();
        let size = match upper {
            'Z' => {
                out.push('Z');
                at = start;
                continue;
            }
            'H' | 'V' => 1,
            'M' | 'L' => 2,
            'C' => 6,
            'A' => 7,
            _ => panic!("comando sconosciuto: {letter}"),
        };
        assert!(
            !numbers.is_empty() && numbers.len().is_multiple_of(size),
            "{data}"
        );
        for chunk in numbers.chunks(size) {
            let base = if letter == upper { [0.0; 2] } else { at };
            let mut values = chunk.to_vec();
            match upper {
                'H' => values = vec![chunk[0] + base[0], at[1]],
                'V' => values = vec![at[0], chunk[0] + base[1]],
                _ => {
                    let first = if upper == 'A' { 5 } else { 0 };
                    for (i, v) in values[first..].iter_mut().enumerate() {
                        *v += base[i % 2];
                    }
                }
            }
            at = [values[values.len() - 2], values[values.len() - 1]];
            if upper == 'M' {
                start = at;
            }
            out.push(if matches!(upper, 'H' | 'V') {
                'L'
            } else {
                upper
            });
            // I resti binari delle somme non contano.
            let texts = values.iter().map(|v| (v * 1e6).round() / 1e6 + 0.0);
            let texts: Vec<String> = texts.map(|v| v.to_string()).collect();
            out.push_str(&texts.join(" "));
        }
    }
    out
}

#[cfg(test)]
fn numbers(text: &str) -> Vec<f64> {
    let mut out = Vec::new();
    let mut word = String::new();
    for c in text.chars().chain([' ']) {
        if c == ' ' || c == '-' || c == '.' && word.contains('.') {
            if !word.is_empty() {
                out.push(word.parse().unwrap());
            }
            word.clear();
        }
        if c != ' ' {
            word.push(c);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn draw(digits: usize, draw: impl Fn(&mut Pen)) -> String {
        let mut out = String::new();
        draw(&mut Pen::new(&mut out, digits));
        out
    }

    #[test]
    fn numbers_have_no_spare_characters() {
        let texts = [0, 5, -50, 100, -1234, 1200].map(|v| decimal(v, 2));
        assert_eq!(texts, ["0", ".05", "-.5", "1", "-12.34", "12"]);
        assert_eq!(decimal(-7, 0), "-7");
    }

    #[test]
    fn the_shortest_form_is_written() {
        let data = draw(2, |pen| {
            pen.start([10000, 20000]);
            pen.line([10050, 20050]);
            pen.line([10100, 20125]);
            pen.line([10100, 30000]);
            pen.line([0, 30000]);
            pen.close();
            pen.start([100, 100]);
            pen.line([200, 100]);
        });
        assert_eq!(data, "M100 200l.5.5.5.75V300H0ZM1 1H2");
        let whole = "M100 200L100.5 200.5L101 201.25L101 300L0 300ZM1 1L2 1";
        assert_eq!(expand(&data), whole);
    }

    #[test]
    fn long_paths_come_back_to_absolute_points_and_stay_exact() {
        let mut seed = 3u32;
        let mut next = |size: i64| {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
            i64::from(seed >> 16) % size - size / 2
        };
        let mut at = [500_000; 2];
        let mut step = || {
            at = at.map(|v| v + next(700));
            at
        };
        let steps: Vec<[[i64; 2]; 3]> = (0..500).map(|_| [step(), step(), step()]).collect();
        for digits in [0, 2, 5] {
            let data = draw(digits, |pen| {
                pen.start([500_000; 2]);
                for (i, points) in steps.iter().enumerate() {
                    match i % 3 {
                        0 => pen.line(points[2]),
                        1 => pen.cubic(*points),
                        _ => {
                            let shape = ["5", "2.5", "-30", "0", "1"].map(str::to_owned);
                            pen.arc(&shape, points[2]);
                        }
                    }
                }
                pen.close();
            });
            let text = |v: i64| (v as f64 / 10f64.powi(digits as i32)).to_string();
            let mut whole = format!("M{0} {0}", text(500_000));
            for (i, points) in steps.iter().enumerate() {
                let (head, from) = [("L", 2), ("C", 0), ("A5 2.5 -30 0 1 ", 2)][i % 3];
                let values: Vec<_> = points[from..].iter().flatten().map(|v| text(*v)).collect();
                whole += &format!("{head}{}", values.join(" "));
            }
            assert_eq!(expand(&data), whole + "Z");
            let longest = data.split(|c: char| c.is_ascii_uppercase()).skip(1);
            let commands = |run: &str| run.matches(|c: char| c.is_ascii_lowercase()).count();
            assert!(longest.map(commands).max().unwrap() <= MAX_RELATIVE as usize);
        }
    }
}
