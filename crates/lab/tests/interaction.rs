use condor_engine::History;
use condor_lab::{DEMO_HISTORY, SessionConfig, learn, replay, strategy};
use std::io::Cursor;

#[test]
fn interactive_lesson_recovers_from_bad_input_and_explains_answers() {
    let mut output = Vec::new();
    learn(Cursor::new("x\n2\n3\nq\n"), &mut output).unwrap();
    let output = String::from_utf8(output).unwrap();
    assert!(output.contains("Введите 1, 2 или 3"));
    assert!(output.contains("Верно."));
    assert!(output.contains("Ответ 1."));
    assert!(output.contains("Верно 1/2"));
}

#[test]
fn replay_commands_drive_actual_orders_and_marks() {
    let history = History::from_csv(DEMO_HISTORY).unwrap();
    let session = SessionConfig::default().build(history).unwrap();
    let mut output = Vec::new();
    replay(
        session,
        Cursor::new("show\nbuy 1 2\nnext\nshow\nclear\nquit\n"),
        &mut output,
    )
    .unwrap();
    let output = String::from_utf8(output).unwrap();
    assert!(output.contains("Заявка 1: Filled"));
    assert!(output.contains("t=1 цены={1: 95}"));
    assert!(output.contains("Клиринг: -1200"));
}

#[test]
fn strategy_command_displays_signed_payoff_and_break_even() {
    let args = ["115", "call:100:7:1:10", "call:110:3:-1:10"].map(str::to_owned);
    let mut output = Vec::new();
    strategy(&args, &mut output).unwrap();
    let output = String::from_utf8(output).unwrap();
    assert!(output.contains("P&L на экспирации: 60"));
    assert!(output.contains("Безубыточность: 104"));
}
