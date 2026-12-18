//! The alphabetical order of names, as the language of the user interface has it.
//!
//! Names are compared letter by letter, accents and capitals left aside: "Éthiopie" stands
//! with the names in E, wherever the code of "É" would put it. A language keeps the letters
//! that its alphabet counts apart: Turkish has ç, ğ, ı, ö, ş and ü, each at its own place, and
//! Spanish has ñ. Spaces and punctuation come first, then digits, then letters; names in the
//! script of the language come before those left in Latin letters.
//!
//! These are the rules of the Unicode collation (CLDR) for the languages of the app, written
//! out for the letters that the names of places are made of. Chinese has no alphabet: it
//! orders its characters by their reading in Mandarin written in Latin letters (pinyin), and
//! `collate/pinyin.txt` is the table of that order. Japanese puts these characters after its
//! kana, in the order of its national standard, which follows their usual reading:
//! `collate/kanji.txt` is that table.

use std::sync::OnceLock;

/// What a name is sorted by. The keys of a language compare the way its alphabet orders the
/// names they were made from.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct SortKey {
    /// A weight per letter, without its accents or its case.
    letters: Vec<u32>,
    /// The name itself, which orders the names that have the same letters.
    text: String,
}

/// The key that orders `text` among the names of a list shown in `language`, a tag such as
/// `fr` or `zh-Hans`. An unknown language gets the order that most languages share.
pub fn sort_key(text: &str, language: &str) -> SortKey {
    let mut key = Key::new(language);
    for letter in text.chars() {
        key.add(letter);
    }
    SortKey {
        letters: key.letters,
        text: text.to_owned(),
    }
}

/// The plain letter of a lower-case Latin letter that carries an accent, a stroke or a tail,
/// or the two plain letters of a ligature. `None` for any other letter.
pub(crate) fn unaccented(letter: char) -> Option<&'static str> {
    let row = ACCENTED
        .iter()
        .find(|(_, accented)| accented.contains(letter));
    row.map(|(plain, _)| *plain)
}

// The kinds of weights, in the order they sort.
/// Spaces and punctuation.
const MARK: u32 = 0;
/// Digits.
const DIGIT: u32 = 1;
/// Letters of the script of the language, where its names come before those in Latin letters.
const FIRST: u32 = 2;
/// Latin letters.
const LATIN: u32 = 3;
/// Kana and Chinese characters in Japanese, where they follow Latin letters.
const NEXT: u32 = 4;
/// Any other letter.
const OTHER: u32 = 5;

/// Step from a letter to the one that an alphabet puts right after it.
const AFTER: u32 = 8;
/// Step from a letter to one that every language counts apart: it comes after the above.
const LATER: u32 = 12;

/// Punctuation in the order it sorts, after the space.
const MARKS: &str =
    "_-\u{2010}\u{2013}\u{2014}\u{30fb},\u{3001};:!?.\u{3002}\u{b7}'\"\u{ab}\u{bb}()[]@*/\\&#%+=";
/// Rank of the punctuation that [`MARKS`] does not list.
const LAST_MARK: u32 = 0xff;

/// Latin letters that are a plain letter with an accent, a stroke or a tail, by plain letter;
/// two plain letters stand for a ligature.
const ACCENTED: &[(&str, &str)] = &[
    ("a", "àáâãäåāăąǎǟǡǻȁȃȧḁạảấầẩẫậắằẳẵặ"),
    ("ae", "æǣǽ"),
    ("b", "ḃḅḇ"),
    ("c", "çćĉċčḉ"),
    ("d", "ðďđḋḍḏḑḓ"),
    ("db", "ȸ"),
    ("dz", "ǆǳ"),
    ("e", "èéêëēĕėęěȅȇȩḕḗḙḛḝẹẻẽếềểễệ"),
    ("f", "ḟ"),
    ("g", "ĝğġģǧǵḡ"),
    ("h", "ĥħȟḣḥḧḩḫẖ"),
    ("i", "ìíîïĩīĭįǐȉȋḭḯỉị"),
    ("ij", "ĳ"),
    ("j", "ĵǰ"),
    ("k", "ķǩḱḳḵ"),
    ("l", "ĺļľŀłḷḹḻḽ"),
    ("lj", "ǉ"),
    ("ll", "ỻ"),
    ("m", "ḿṁṃ"),
    ("n", "ñńņňǹṅṇṉṋ"),
    ("nj", "ǌ"),
    ("o", "òóôõöøōŏőơǒǫǭǿȍȏȫȭȯȱṍṏṑṓọỏốồổỗộớờởỡợ"),
    ("oe", "œ"),
    ("p", "ṕṗ"),
    ("qp", "ȹ"),
    ("r", "ŕŗřȑȓṙṛṝṟ"),
    ("s", "śŝşšſșṡṣṥṧṩẛ"),
    ("ss", "ß"),
    ("t", "ţťțṫṭṯṱẗ"),
    ("ts", "ƾ"),
    ("u", "ùúûüũūŭůűųưǔǖǘǚǜȕȗṳṵṷṹṻụủứừửữự"),
    ("v", "ṽṿ"),
    ("w", "ŵẁẃẅẇẉẘ"),
    ("x", "ẋẍ"),
    ("y", "ýÿŷȳẏẙỳỵỷỹ"),
    ("z", "źżžẑẓẕ"),
    ("zw", "ƍ"),
];

/// Latin letters that every language counts apart, with the plain letter they come after
/// and how far after it.
const APART: [(char, char, u32); 6] = [
    ('ı', 'i', LATER),
    ('ŋ', 'n', LATER),
    ('ŧ', 't', LATER),
    ('þ', 'z', LATER),
    ('ǝ', 'e', LATER),
    ('ə', 'e', LATER + 1),
];

/// The letters that the Turkish alphabet counts apart, with the plain letter they come after.
const TURKISH: [(char, char); 6] = [
    ('ç', 'c'),
    ('ğ', 'g'),
    ('ı', 'h'),
    ('ö', 'o'),
    ('ş', 's'),
    ('ü', 'u'),
];

/// The same for the Spanish alphabet.
const SPANISH: [(char, char); 1] = [('ñ', 'n')];

/// Small and voiced kana, by the plain, full-size katakana they count as.
const KANA_FORMS: [(char, &str); 32] = [
    ('ア', "ァ"),
    ('イ', "ィ"),
    ('ウ', "ゥヴ"),
    ('エ', "ェ"),
    ('オ', "ォ"),
    ('カ', "ガヵ"),
    ('キ', "ギ"),
    ('ク', "グ"),
    ('ケ', "ゲヶ"),
    ('コ', "ゴ"),
    ('サ', "ザ"),
    ('シ', "ジ"),
    ('ス', "ズ"),
    ('セ', "ゼ"),
    ('ソ', "ゾ"),
    ('タ', "ダ"),
    ('チ', "ヂ"),
    ('ツ', "ッヅ"),
    ('テ', "デ"),
    ('ト', "ド"),
    ('ハ', "バパ"),
    ('ヒ', "ビピ"),
    ('フ', "ブプ"),
    ('ヘ', "ベペ"),
    ('ホ', "ボポ"),
    ('ヤ', "ャ"),
    ('ユ', "ュ"),
    ('ヨ', "ョ"),
    ('ワ', "ヮヷ"),
    ('ヰ', "ヸ"),
    ('ヱ', "ヹ"),
    ('ヲ', "ヺ"),
];

/// Plain katakana by the vowel they end with, which a long vowel mark repeats.
const KANA_VOWELS: [(char, &str); 5] = [
    ('ア', "アカサタナハマヤラワ"),
    ('イ', "イキシチニヒミリヰ"),
    ('ウ', "ウクスツヌフムユル"),
    ('エ', "エケセテネヘメレヱ"),
    ('オ', "オコソトノホモヨロヲ"),
];

/// The Arabic letter alef.
const ALEF: char = '\u{627}';
/// The alef with a madda, which counts as two alefs.
const ALEF_MADDA: char = '\u{622}';

/// A table of Chinese characters in the order that a language gives them.
struct HanOrder {
    /// The characters in order, within a text that tells where the order comes from.
    text: &'static str,
    /// The words that are not read like their first character alone: before the second
    /// character, the first is filed right after a third.
    compounds: &'static [(char, char, char)],
    /// The place in the table of each character of the main block of Unicode, counted from 1,
    /// and 0 for those that the table lacks. Worked out when a first name needs it.
    ranks: OnceLock<Vec<u16>>,
}

/// Chinese orders its characters by their reading in Mandarin written in Latin letters
/// (pinyin). The Unicode collation lists three words that are read otherwise.
static PINYIN: HanOrder = HanOrder {
    text: include_str!("collate/pinyin.txt"),
    compounds: &[
        // Chongqing: "chóng", where the character alone is read "zhòng".
        ('重', '庆', '虫'),
        // Shenyang: "shěn", ahead of the character alone.
        ('沈', '阳', '弞'),
        // The Tibetan language: "zàng", where the character alone is read "cáng".
        ('藏', '文', '銺'),
    ],
    ranks: OnceLock::new(),
};

/// Japanese orders them the way its national standard does, by their usual reading.
static KANJI: HanOrder = HanOrder {
    text: include_str!("collate/kanji.txt"),
    compounds: &[],
    ranks: OnceLock::new(),
};

/// The code of the first Chinese character of the main block of Unicode.
const FIRST_HAN: u32 = 0x4e00;
/// How many characters the block holds.
const HAN_COUNT: usize = 0x5200;
/// Added to the place of a Chinese character in a table: these characters then come after
/// the kana, whose codes are smaller.
const LISTED: u32 = 0x4000;
/// Added to the code of a Chinese character that a table lacks: it comes after the others.
const UNLISTED: u32 = 0x1_0000;

/// The scripts that the languages of the app are written in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Script {
    Latin,
    Cyrillic,
    Arabic,
    Devanagari,
    Kana,
    Han,
    Other,
}

fn script(letter: char) -> Script {
    match letter {
        'a'..='z' | 'A'..='Z' | '\u{c0}'..='\u{2af}' | '\u{1e00}'..='\u{1eff}' => Script::Latin,
        '\u{400}'..='\u{52f}' => Script::Cyrillic,
        '\u{600}'..='\u{6ff}' | '\u{750}'..='\u{77f}' => Script::Arabic,
        '\u{900}'..='\u{97f}' => Script::Devanagari,
        '\u{3041}'..='\u{3096}' | '\u{30a1}'..='\u{30fa}' => Script::Kana,
        '\u{3400}'..='\u{4dbf}'
        | '\u{4e00}'..='\u{9fff}'
        | '\u{f900}'..='\u{faff}'
        | '\u{20000}'..='\u{323af}' => Script::Han,
        _ => Script::Other,
    }
}

/// A key in the making.
struct Key {
    letters: Vec<u32>,
    /// The letters that the alphabet of the language counts apart.
    own: &'static [(char, char)],
    turkish: bool,
    /// The script of the language, when its names come before those in Latin letters.
    first: Option<Script>,
    japanese: bool,
    /// The order of Chinese characters, in the languages that have one.
    han_order: Option<&'static HanOrder>,
    /// The vowel that a long vowel mark would repeat: the one of the kana just before.
    vowel: Option<char>,
    /// The Chinese character just before and the place of its weight: a word may read it
    /// otherwise.
    han: Option<(char, usize)>,
}

impl Key {
    fn new(language: &str) -> Self {
        let primary = language.split('-').next().unwrap_or(language);
        Self {
            letters: Vec::new(),
            own: match primary {
                "tr" => &TURKISH,
                "es" => &SPANISH,
                _ => &[],
            },
            turkish: primary == "tr",
            first: match primary {
                "ru" => Some(Script::Cyrillic),
                "ar" => Some(Script::Arabic),
                "hi" => Some(Script::Devanagari),
                "zh" => Some(Script::Han),
                _ => None,
            },
            japanese: primary == "ja",
            han_order: match primary {
                "zh" => Some(&PINYIN),
                "ja" => Some(&KANJI),
                _ => None,
            },
            vowel: None,
            han: None,
        }
    }

    /// Adds a letter of the name, in either case.
    fn add(&mut self, letter: char) {
        let letter = narrow(letter);
        if self.turkish && letter.is_uppercase() && letter != 'İ' {
            // Turkish writes the capital of "ı" as "I", accents or not, and that of "i" as "İ".
            let lower = letter.to_lowercase().next().unwrap_or(letter);
            if lower == 'i' || unaccented(lower) == Some("i") {
                self.add_lower('ı');
                return;
            }
        }
        for lower in letter.to_lowercase() {
            self.add_lower(lower);
        }
    }

    fn add_lower(&mut self, letter: char) {
        if ignored(letter) {
            return;
        }
        let vowel = self.vowel.take();
        let han = self.han.take();
        if letter.is_ascii_lowercase() {
            self.letter(letter, 0);
        } else if letter == 'ー' {
            // After a kana, the mark repeats its vowel; anywhere else it is a mere sign.
            match vowel {
                Some(vowel) => self.letter(vowel, 0),
                None => self.push(MARK, LAST_MARK, 0),
            }
        } else if let Some(rank) = mark(letter) {
            self.push(MARK, rank, 0);
        } else if let Some(value) = digit(letter) {
            self.push(DIGIT, value, 0);
        } else {
            match script(letter) {
                Script::Latin => self.add_latin(letter),
                Script::Kana => {
                    let plain = kana(letter);
                    let row = KANA_VOWELS.iter().find(|(_, row)| row.contains(plain));
                    self.vowel = row.map(|(vowel, _)| *vowel);
                    self.letter(plain, 0);
                }
                Script::Han => match self.han_order {
                    Some(order) => self.add_han(order, letter, han),
                    None => self.letter(letter, 0),
                },
                _ if letter == ALEF_MADDA => {
                    self.letter(ALEF, 0);
                    self.letter(ALEF, 0);
                }
                _ => {
                    let (letter, step) = variant(letter).unwrap_or((letter, 0));
                    self.letter(letter, step);
                }
            }
        }
    }

    /// Adds a lower-case Latin letter that is not a plain one.
    fn add_latin(&mut self, letter: char) {
        let own = self.own.iter().find(|(own, _)| *own == letter);
        let apart = APART.iter().find(|(apart, ..)| *apart == letter);
        if let Some((_, plain)) = own {
            self.letter(*plain, AFTER);
        } else if let Some(plain) = unaccented(letter) {
            for plain in plain.chars() {
                self.letter(plain, 0);
            }
        } else if let Some((_, plain, step)) = apart {
            self.letter(*plain, *step);
        } else {
            // A letter that the tables do not know: after "z", in the order of the codes.
            self.letter(letter, 0);
        }
    }

    /// Adds a letter, or the letter that comes `step` after it.
    fn letter(&mut self, letter: char, step: u32) {
        let class = self.class(script(letter));
        self.push(class, u32::from(letter), step);
    }

    /// The kind of weight of the letters of a script.
    fn class(&self, script: Script) -> u32 {
        if script == Script::Latin {
            LATIN
        } else if self.first == Some(script) {
            FIRST
        } else if self.japanese && matches!(script, Script::Kana | Script::Han) {
            NEXT
        } else {
            OTHER
        }
    }

    /// Adds a Chinese character in a language that has an order for them. `before` is the
    /// character just before it, if any, and the place of its weight.
    fn add_han(&mut self, order: &HanOrder, letter: char, before: Option<(char, usize)>) {
        let class = self.class(Script::Han);
        let compound = before.and_then(|(first, place)| {
            let words = order.compounds.iter();
            let word = words
                .copied()
                .find(|(start, end, _)| (*start, *end) == (first, letter))?;
            Some((order.rank(word.2)?, place))
        });
        if let Some((rank, place)) = compound
            && let Some(weight) = self.letters.get_mut(place)
        {
            *weight = weight_of(class, LISTED + rank, AFTER);
        }
        self.han = Some((letter, self.letters.len()));
        let code = match order.rank(letter) {
            Some(rank) => LISTED + rank,
            None => UNLISTED + u32::from(letter),
        };
        self.push(class, code, 0);
    }

    fn push(&mut self, class: u32, code: u32, step: u32) {
        self.letters.push(weight_of(class, code, step));
    }
}

/// A weight: its kind first, then the code of a letter or its rank, then a step after it.
fn weight_of(class: u32, code: u32, step: u32) -> u32 {
    (class << 28) | (code << 4) | step
}

impl HanOrder {
    /// The place of a Chinese character in the table, counted from 1. `None` for a character
    /// that the table lacks.
    fn rank(&self, letter: char) -> Option<u32> {
        let place = |letter: char| {
            let place = usize::try_from(u32::from(letter).checked_sub(FIRST_HAN)?).ok()?;
            (place < HAN_COUNT).then_some(place)
        };
        let ranks = self.ranks.get_or_init(|| {
            let mut ranks = vec![0; HAN_COUNT];
            // The text around the table has no Chinese character: only the table is read.
            for (position, place) in self.text.chars().filter_map(place).enumerate() {
                ranks[place] = u16::try_from(position + 1).unwrap_or(u16::MAX);
            }
            ranks
        });
        let rank = ranks[place(letter)?];
        (rank != 0).then(|| u32::from(rank))
    }
}

/// The full-width forms of ASCII, which Chinese and Japanese texts use, as ASCII.
fn narrow(letter: char) -> char {
    match letter {
        '\u{ff01}'..='\u{ff5e}' => char::from_u32(u32::from(letter) - 0xfee0).unwrap_or(letter),
        other => other,
    }
}

/// Signs that do not count: accents written apart from their letter, the short vowels and the
/// lengthening stroke of Arabic, the dot under a Hindi letter, the voicing marks of kana, and
/// what only joins letters or tells their direction.
fn ignored(letter: char) -> bool {
    matches!(
        letter,
        '\u{300}'..='\u{36f}'
            | '\u{ad}'
            | '\u{200b}'..='\u{200f}'
            | '\u{202a}'..='\u{202e}'
            | '\u{2060}'..='\u{2069}'
            | '\u{fe00}'..='\u{fe0f}'
            | '\u{feff}'
            | '\u{61c}'
            | '\u{640}'
            | '\u{64b}'..='\u{65f}'
            | '\u{670}'
            | '\u{900}'
            | '\u{93c}'
            | '\u{951}'..='\u{954}'
            | '\u{3099}'
            | '\u{309a}'
    )
}

/// The rank of a space or of a punctuation mark; `None` for letters and digits.
fn mark(letter: char) -> Option<u32> {
    if letter.is_whitespace() {
        return Some(0);
    }
    let plain = match letter {
        '\u{2011}' => '\u{2010}',
        '\u{2018}' | '\u{2019}' => '\'',
        '\u{201c}' | '\u{201d}' => '"',
        other => other,
    };
    if let Some(position) = MARKS.chars().position(|mark| mark == plain) {
        return u32::try_from(position + 1).ok();
    }
    // The sign that repeats a Chinese character in Japanese is no letter.
    if letter == '\u{3005}' {
        return Some(LAST_MARK - 1);
    }
    let sign = letter.is_ascii_punctuation()
        || matches!(
            letter,
            '\u{a1}'..='\u{bf}'
                | '\u{d7}'
                | '\u{f7}'
                | '\u{2000}'..='\u{2bff}'
                | '\u{2e00}'..='\u{2e7f}'
                | '\u{3000}'..='\u{303f}'
                | '\u{30a0}'
                | '\u{fe10}'..='\u{fe6f}'
                | '\u{ff5f}'..='\u{ff65}'
        );
    (sign && !letter.is_alphanumeric()).then_some(LAST_MARK)
}

/// The value of a digit, in the scripts that have digits of their own.
fn digit(letter: char) -> Option<u32> {
    let zero = match letter {
        '0'..='9' => '0',
        '\u{660}'..='\u{669}' => '\u{660}',
        '\u{6f0}'..='\u{6f9}' => '\u{6f0}',
        '\u{966}'..='\u{96f}' => '\u{966}',
        _ => return None,
    };
    Some(u32::from(letter) - u32::from(zero))
}

/// The plain, full-size katakana that a kana counts as.
fn kana(letter: char) -> char {
    let katakana = match letter {
        'ぁ'..='ゖ' => char::from_u32(u32::from(letter) + 0x60).unwrap_or(letter),
        other => other,
    };
    let row = KANA_FORMS
        .iter()
        .find(|(_, forms)| forms.contains(katakana));
    row.map_or(katakana, |(plain, _)| *plain)
}

/// A letter that counts as another letter of its script, or that comes right after it.
fn variant(letter: char) -> Option<(char, u32)> {
    Some(match letter {
        // Cyrillic: ё and ѐ are е, ѓ and ґ are г, ѝ is и, ќ is к, ў is у.
        '\u{450}' | '\u{451}' => ('\u{435}', 0),
        '\u{453}' | '\u{491}' => ('\u{433}', 0),
        '\u{45d}' => ('\u{438}', 0),
        '\u{45c}' => ('\u{43a}', 0),
        '\u{45e}' => ('\u{443}', 0),
        // Cyrillic letters of other alphabets: ђ after д, є after е, ѕ after з, і and ї
        // after и, ј after й, љ after л, њ after н, ћ after т, џ after ч.
        '\u{452}' => ('\u{434}', AFTER),
        '\u{454}' => ('\u{435}', AFTER),
        '\u{455}' => ('\u{437}', AFTER),
        '\u{456}' | '\u{457}' => ('\u{438}', AFTER),
        '\u{458}' => ('\u{439}', AFTER),
        '\u{459}' => ('\u{43b}', AFTER),
        '\u{45a}' => ('\u{43d}', AFTER),
        '\u{45b}' => ('\u{442}', AFTER),
        '\u{45f}' => ('\u{447}', AFTER),
        // Arabic: the hamza and the letters that carry one are an alef, the tied teh is a
        // teh, the dotless yeh and the Persian one are a yeh.
        '\u{621}' | '\u{623}'..='\u{626}' => (ALEF, 0),
        '\u{671}' => (ALEF, AFTER),
        '\u{629}' => ('\u{62a}', 0),
        '\u{649}' | '\u{6cc}' => ('\u{64a}', 0),
        // Letters added for other languages: peh after beh, tcheh after jeem, jeh after
        // zain, veh after feh, keheh and gaf after kaf.
        '\u{67e}' => ('\u{628}', AFTER),
        '\u{686}' => ('\u{62c}', AFTER),
        '\u{698}' => ('\u{632}', AFTER),
        '\u{6a4}' => ('\u{641}', AFTER),
        '\u{6a9}' => ('\u{643}', AFTER),
        '\u{6af}' => ('\u{643}', LATER),
        // Devanagari: the sign om comes before every letter, the moon dot is the dot, and a
        // letter written in one piece with a dot under it is that letter.
        '\u{950}' => ('\u{900}', AFTER),
        '\u{901}' => ('\u{902}', 0),
        '\u{929}' => ('\u{928}', 0),
        '\u{931}' => ('\u{930}', 0),
        '\u{934}' => ('\u{933}', 0),
        '\u{958}' => ('\u{915}', 0),
        '\u{959}' => ('\u{916}', 0),
        '\u{95a}' => ('\u{917}', 0),
        '\u{95b}' => ('\u{91c}', 0),
        '\u{95c}' => ('\u{921}', 0),
        '\u{95d}' => ('\u{922}', 0),
        '\u{95e}' => ('\u{92b}', 0),
        '\u{95f}' => ('\u{92f}', 0),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Checks that a list written in the right order is put back in it from other orders.
    fn assert_order(language: &str, expected: &[&str]) {
        let mut reversed = expected.to_vec();
        reversed.reverse();
        let mut by_code = expected.to_vec();
        by_code.sort_unstable();
        for mut names in [reversed, by_code] {
            names.sort_by_cached_key(|name| sort_key(name, language));
            assert_eq!(names, expected, "in {language}");
        }
    }

    /// Whether two names are made of the same letters, accents and case left aside.
    fn same_letters(language: &str, first: &str, second: &str) -> bool {
        sort_key(first, language).letters == sort_key(second, language).letters
    }

    #[test]
    fn accents_and_capitals_leave_a_name_in_its_place() {
        assert_order(
            "fr",
            &[
                "Danemark",
                "Égypte",
                "Émirats arabes unis",
                "Équateur",
                "Érythrée",
                "Espagne",
                "Estonie",
                "Eswatini",
                "États-Unis",
                "Éthiopie",
                "Finlande",
                "Île de Man",
                "Îles Cook",
                "Îles Féroé",
                "Inde",
                "Italie",
                "Zimbabwe",
            ],
        );
        assert_order(
            "de",
            &[
                "Afghanistan",
                "Ägypten",
                "Albanien",
                "Äquatorialguinea",
                "Argentinien",
                "Äthiopien",
                "Oman",
                "Österreich",
                "Pakistan",
                "Zypern",
            ],
        );
        assert_order(
            "pt",
            &[
                "Afeganistão",
                "África",
                "África do Sul",
                "Albânia",
                "Ásia",
                "Áustria",
                "Índia",
                "Indonésia",
                "Omã",
                "Óregon",
            ],
        );
        for language in ["en", "it", "nl", "es"] {
            assert_order(
                language,
                &[
                    "Iceland",
                    "Île-de-France",
                    "India",
                    "Oslo",
                    "Østlandet",
                    "Oxford",
                    "Uruguay",
                    "Ústí nad Labem",
                    "Uzbekistan",
                ],
            );
        }
        assert_order("en", &["alpha", "Bravo", "CHARLIE", "delta", "Echo"]);
        // An accent written apart from its letter counts no more than one written with it.
        assert!(same_letters("fr", "E\u{301}thiopie", "ethiopie"));
        assert!(same_letters("fr", "ÉTHIOPIE", "Éthiopie"));
        assert!(!same_letters("fr", "Éthiopie", "Ethiopia"));
    }

    #[test]
    fn turkish_keeps_the_letters_of_its_alphabet() {
        assert_order(
            "tr",
            &[
                "Cezayir",
                "Cibuti",
                "Çad",
                "Çekya",
                "Çin",
                "Danimarka",
                "Gana",
                "Guatemala",
                "Güney Afrika",
                "Hindistan",
                "Irak",
                "Isparta",
                "İngiltere",
                "İran",
                "İrlanda",
                "İspanya",
                "İsrail",
                "İsveç",
                "İsviçre",
                "İtalya",
                "İzlanda",
                "Japonya",
                "Norveç",
                "Özbekistan",
                "Pakistan",
                "Sırbistan",
                "Slovakya",
                "Suriye",
                "Şili",
                "Tayland",
                "Uganda",
                "Ukrayna",
                "Umman",
                "Uruguay",
                "Ürdün",
                "Vanuatu",
            ],
        );
        // "I" is the capital of "ı", and "İ" that of "i".
        assert!(same_letters("tr", "IRAK", "ırak"));
        assert!(same_letters("tr", "İRAN", "iran"));
        assert!(!same_letters("tr", "Irak", "irak"));
        // A circumflex is an accent in Turkish too.
        assert!(same_letters("tr", "Hâkkari", "Hakkari"));

        // The same names where these letters are only letters with an accent.
        assert_order(
            "en",
            &[
                "Çad",
                "Cezayir",
                "Çin",
                "Danimarka",
                "Guatemala",
                "Güney Afrika",
                "İngiltere",
                "Irak",
                "İran",
                "Isparta",
                "Özbekistan",
                "Pakistan",
                "Şili",
                "Sırbistan",
                "Slovakya",
            ],
        );
        assert!(same_letters("en", "İRAN", "iran"));
        assert!(same_letters("en", "Irak", "irak"));
    }

    #[test]
    fn spanish_puts_its_own_letter_after_n() {
        assert_order(
            "es",
            &["Navarra", "Níger", "Noruega", "Nuevo León", "Ñuble", "Omán"],
        );
        assert_order("es", &["Catalunya", "Cataluña"]);
        assert_order("fr", &["Cataluña", "Catalunya"]);
        assert_order("fr", &["Navarra", "Noruega", "Ñuble", "Nuevo León"]);
    }

    #[test]
    fn letters_of_other_alphabets_go_where_every_language_puts_them() {
        // A stroke counts like an accent, and a ligature like its two letters.
        assert_order("en", &["Lodz", "Łódź", "Lodzer", "Lublin"]);
        assert_order("de", &["Strasbourg", "Straße", "Strassen", "Stuttgart"]);
        assert_order("en", &["Aarhus", "Ærø", "Afrika"]);
        assert_order("fr", &["Odense", "Œuvre", "Offenbach"]);
        assert_order("nl", &["Ierland", "IJsland", "Italië"]);
        assert!(same_letters("de", "Straße", "STRASSE"));
        assert!(same_letters("en", "Đà Nẵng", "da nang"));
        // The dotless "ı" follows "i" outside Turkish, and "þ" ends the alphabet.
        assert_order("en", &["Kiev", "Kırklareli", "Kyoto"]);
        assert_order("en", &["Tórshavn", "Zagreb", "Þingvellir"]);
        assert_order("en", &["Azerbaijan", "Azərbaycan", "Azores"]);
    }

    #[test]
    fn spaces_and_punctuation_come_before_letters() {
        assert_order("es", &["La Rioja", "Lazio"]);
        assert_order(
            "fr",
            &[
                "Cote",
                "Côte d'Ivoire",
                "Côte-d'Or",
                "Côtes-d'Armor",
                "Val-d’Oise",
                "Val-de-Marne",
            ],
        );
        assert_order("en", &["Area 10", "Area 2", "Area A", "Areas"]);
        // Either apostrophe, and either width of a sign, is the same sign.
        assert!(same_letters("fr", "Val-d'Oise", "Val-d’Oise"));
        assert!(same_letters("ja", "Ａ＝１", "a=1"));
    }

    #[test]
    fn names_made_of_the_same_letters_keep_a_fixed_order() {
        let key = |name| sort_key(name, "fr");
        assert!(key("Cote") < key("Côte"));
        assert!(key("Côte") < key("cote"));
        assert_eq!(key("Côte"), key("Côte"));
    }

    #[test]
    fn russian_follows_its_alphabet() {
        assert_order(
            "ru",
            &[
                "Австрия",
                "Египет",
                "Израиль",
                "Иордания",
                "Ирак",
                "Иран",
                "Исландия",
                "Испания",
                "Италия",
                "Йемен",
                "Кабо-Верде",
                "Казахстан",
                "Эстония",
                "Япония",
            ],
        );
        // "ё" is filed with "е", and "й" is a letter of its own after "и".
        assert_order("ru", &["Елец", "Ёлкино", "Ельня"]);
        assert!(same_letters("ru", "ЁЛКИНО", "елкино"));
        assert!(!same_letters("ru", "Йемен", "Иемен"));
        // Names left in Latin letters come after the others.
        assert_order("ru", &["Австрия", "Япония", "Finistère", "Østlandet"]);
        assert_order("en", &["Finistère", "Østlandet", "Австрия", "Япония"]);
    }

    #[test]
    fn arabic_follows_its_alphabet() {
        // The hamza on or under an alef does not move a name, nor does the article.
        assert_order(
            "ar",
            &[
                "آيسلندا",
                "إسبانيا",
                "أستراليا",
                "الأردن",
                "الإمارات العربية المتحدة",
                "البرازيل",
                "الجزائر",
                "الصين",
                "ألمانيا",
                "اليابان",
                "اليمن",
                "أوكرانيا",
                "إيران",
                "باكستان",
                "تركيا",
                "تونس",
                "فرنسا",
                "مصر",
                "Finistère",
            ],
        );
        // Short vowels and the lengthening stroke do not count.
        assert!(same_letters(
            "ar",
            "\u{645}\u{64e}\u{635}\u{631}",
            "\u{645}\u{635}\u{631}"
        ));
        assert!(same_letters(
            "ar",
            "\u{645}\u{640}\u{635}\u{631}",
            "\u{645}\u{635}\u{631}"
        ));
    }

    #[test]
    fn hindi_follows_its_alphabet() {
        // The dot under a letter does not move a name.
        assert_order(
            "hi",
            &[
                "जर्मनी",
                "जापान",
                "पाकिस्तान",
                "फ़िजी",
                "फ़िनलैण्ड",
                "फिलीपींस",
                "फ़िलीपीन्स",
                "फ़्रान्स",
                "ब्राज़ील",
                "भारत",
                "मिस्र",
                "संयुक्त राज्य",
                "Finistère",
            ],
        );
        assert!(same_letters("hi", "\u{95e}", "\u{92b}\u{93c}"));
        assert!(same_letters("hi", "\u{92b}\u{93c}", "\u{92b}"));
        // The sign om comes before the first letter.
        assert!(sort_key("\u{950}", "hi") < sort_key("\u{905}", "hi"));
    }

    #[test]
    fn japanese_follows_the_order_of_its_syllables() {
        // Voiced and small kana are filed with the plain ones, and a long vowel mark with
        // the vowel it lengthens. Latin letters come first, Chinese characters last.
        assert_order(
            "ja",
            &[
                "Finistère",
                "ガーナ",
                "カーボベルデ",
                "ガイアナ",
                "カザフスタン",
                "カタール",
                "カナダ",
                "ガボン",
                "カメルーン",
                "ガンビア",
                "カンボジア",
                "コートジボワール",
                "コスタリカ",
                "コソボ共和国",
                "コモロ",
                "コロンビア",
                "ハイチ",
                "パナマ",
                "バヌアツ",
                "バハマ",
                "フランス",
                "日本",
            ],
        );
        // The Chinese characters of Japanese (kanji) come in the order of the Japanese
        // standard, by their usual reading: "ei", "kan", "chū", "nan", "nichi", "hoku".
        assert_order(
            "ja",
            &[
                "フランス",
                "英国",
                "韓国",
                "中国",
                "南アフリカ",
                "日本",
                "北マケドニア",
            ],
        );
        // The sign that repeats a kanji comes before any kanji.
        assert_order("ja", &["日々", "日日", "日本"]);
        // A kanji that the standard lacks comes after those it has; the table holds the 6355
        // of the standard, each once.
        assert!(sort_key("熙", "ja") < sort_key("\u{4e02}", "ja"));
        let block = '\u{4e00}'..='\u{9fff}';
        let mut ranks: Vec<u32> = block.filter_map(|letter| KANJI.rank(letter)).collect();
        ranks.sort_unstable();
        assert!(ranks.iter().copied().eq(1..=6355));
        assert!(same_letters("ja", "かな", "カナ"));
        assert!(same_letters("ja", "コート", "コオト"));
        assert!(!same_letters("ja", "ンー", "ンン"));
    }

    #[test]
    fn chinese_follows_the_readings_of_its_characters() {
        // "Dānmài", "Déguó", "Fǎguó", "Rìběn", "Yìdàlì", "Zhōngguó": the order of the readings
        // in Latin letters, whatever the codes of the characters are. Names in Latin letters
        // come after.
        assert_order(
            "zh-Hans",
            &[
                "丹麦",
                "德国",
                "法国",
                "日本",
                "意大利",
                "中国",
                "Finistère",
            ],
        );
        // Chongqing is read "chóng" and comes among the names in C, though its first character
        // alone is read "zhòng", as in the last name here. Shenyang comes ahead of the other
        // words in "shěn".
        assert_order(
            "zh-Hans",
            &[
                "北京", "成都", "重庆", "大连", "上海", "沈阳", "沈默", "中国", "重要",
            ],
        );
        // The traditional form of a character is filed next to the simplified one.
        assert_order("zh-Hans", &["丹麦", "丹麥", "德国", "德國", "法国"]);
        // Japanese reads these characters otherwise and has another order for them, where the
        // last two names change places.
        assert_order("ja", &["フランス", "中国", "日本"]);
        // A character that the table lacks comes after those it has, and before Latin letters.
        let key = |name| sort_key(name, "zh-Hans");
        assert!(key("中") < key("\u{3400}"));
        assert!(key("\u{3400}") < key("a"));
        assert_eq!(PINYIN.rank('\u{3400}'), None);
        assert_eq!(PINYIN.rank('a'), None);
        // The table holds every character of the block, each once.
        let block = '\u{4e00}'..='\u{9fff}';
        let mut ranks: Vec<u32> = block.filter_map(|letter| PINYIN.rank(letter)).collect();
        ranks.sort_unstable();
        assert!(ranks.iter().copied().eq(1..=0x5200));
    }
}
