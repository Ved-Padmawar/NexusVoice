use super::*;

const SINGLE_FILLER: usize = 3;

#[test]
fn a_word_is_deleted_only_when_the_model_is_sure_of_it() {
    let even = Crf {
        start: [0.; ACTIONS],
        end: [0.; ACTIONS],
        transitions: [[0.; ACTIONS]; ACTIONS],
    };
    let word = |filler| {
        let mut scores = [-20.; ACTIONS];
        scores[KEEP] = 0.;
        scores[SINGLE_FILLER] = filler;
        scores
    };
    // Chances of about 99% and 60%.
    let words = [word(4.6), word(-9.), word(0.4)];
    let crf = even.constrained(0.);
    assert_eq!(crf.decode(&words, 0.7), [SINGLE_FILLER, KEEP, KEEP]);
    assert_eq!(
        crf.decode(&words, 0.5),
        [SINGLE_FILLER, KEEP, SINGLE_FILLER]
    );
}
