//! What a reader and the spelling checker take a paragraph's text to be

use crate::services::spelling::Speller;

fn dictionary() -> Option<Speller> {
    let d = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/dictionaries");
    Speller::new("en-US", &std::fs::read(d.join("en_US.aff")).ok()?, &std::fs::read(d.join("en_US.dic")).ok()?).ok()
}

#[test]
fn a_combining_mark_is_part_of_its_word() {
    let sp = dictionary().expect("the en_US fixture dictionary");
    let nfd: Vec<char> = "nai\u{308}ve".chars().collect();
    let errors = sp.errors(&nfd);
    assert!(errors.iter().all(|e| e.end() == nfd.len() || nfd.get(e.end()).is_some_and(|c| !('\u{300}'..='\u{36f}').contains(c))), "{errors:?}");
    let nfc: Vec<char> = "na\u{ef}ve".chars().collect();
    assert_eq!(errors.len(), sp.errors(&nfc).len(), "decomposed and composed spell the word alike");
    assert_eq!(errors.first().map(|e| (e.start, e.len)), Some((0, 6)), "the whole word, its mark included");
}
