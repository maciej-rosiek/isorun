use isorun_input::combat::lines_since;
use isorun_webtiles::{initial_state, reduce, GameMessage};
use serde_json::json;

fn texts(v: Vec<&GameMessage>) -> Vec<&str> {
    v.into_iter().map(|l| l.text.as_str()).collect()
}

fn msgs(state: &mut isorun_webtiles::GameState, rollback: usize, lines: &[&str]) {
    let messages: Vec<_> = lines.iter().map(|t| json!({"text": t, "turn": 5, "channel": 0})).collect();
    reduce(state, &json!({"msg": "msgs", "rollback": rollback, "messages": messages}));
}

#[test]
fn equal_lines_after_the_one_read_are_new() {
    let mut st = initial_state();
    msgs(&mut st, 0, &["There are monsters nearby!", "There are monsters nearby!"]);
    let last = st.messages.last_seq;
    msgs(&mut st, 0, &["There are monsters nearby!", "You hit the bat."]);
    assert_eq!(texts(lines_since(&st.messages.lines, last)), ["There are monsters nearby!", "You hit the bat."]);
}

#[test]
fn a_rollback_does_not_bring_the_turn_back() {
    let mut st = initial_state();
    msgs(&mut st, 0, &["You hit the bat.", "Really attack? (y/n)"]);
    let last = st.messages.last_seq;
    // the prompt was a temporary line: crawl takes it back and goes on
    msgs(&mut st, 1, &["You kill the bat!"]);
    assert_eq!(texts(lines_since(&st.messages.lines, last)), ["You kill the bat!"]);
    assert_eq!(texts(lines_since(&st.messages.lines, 0)), ["You hit the bat.", "You kill the bat!"]);
}

#[test]
fn a_new_game_goes_on_counting() {
    let mut st = initial_state();
    msgs(&mut st, 0, &["You die..."]);
    let last = st.messages.last_seq;
    reduce(&mut st, &json!({"msg": "game_client", "version": "x", "content": ""}));
    msgs(&mut st, 0, &["Welcome, Player."]);
    assert_eq!(texts(lines_since(&st.messages.lines, last)), ["Welcome, Player."]);
}
