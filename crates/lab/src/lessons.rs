use std::io::{self, BufRead, Write};

struct Lesson {
    question: &'static str,
    choices: [&'static str; 3],
    correct: usize,
    explanation: &'static str,
}

const LESSONS: &[Lesson] = &[
    Lesson {
        question: "Лонг на 2 контракта вырос со 100 до 105 тиков. Один тик стоит 100 копеек. Каков P&L без комиссий?",
        choices: ["500 копеек", "1 000 копеек", "10 000 копеек"],
        correct: 2,
        explanation: "Пять тиков × 100 копеек × два контракта = 1 000 копеек.",
    },
    Lesson {
        question: "При клиринге начислено 1 000 копеек вариационной маржи. Цена после клиринга не изменилась. Каков новый нереализованный P&L?",
        choices: ["0 копеек", "1 000 копеек", "−1 000 копеек"],
        correct: 1,
        explanation: "Начисление уже находится в денежном остатке. Клиринг переносит базу расчёта на текущую цену.",
    },
    Lesson {
        question: "В стакане продавец предлагает цену 101. Исполнится ли лимитная покупка по 100 прямо сейчас?",
        choices: [
            "Да, по 101",
            "Да, по 100",
            "Нет, заявка ждёт цену 100 или ниже",
        ],
        correct: 3,
        explanation: "Лимит покупки — максимальная разрешённая цена. Текущая цена продавца выше.",
    },
    Lesson {
        question: "Премия Call составила 4, страйк 100, цена на экспирации 110. Каков P&L покупателя на единицу?",
        choices: ["6", "10", "14"],
        correct: 1,
        explanation: "Выплата равна 110 − 100 = 10. Уплаченная премия уменьшает результат до 6.",
    },
    Lesson {
        question: "Дельта Call равна 0,6. Базовый актив вырос на 1 при прочих равных. Как примерно изменилась премия?",
        choices: ["Снизилась на 0,6", "Выросла на 0,6", "Выросла на 6"],
        correct: 2,
        explanation: "Дельта показывает локальное изменение премии на единицу цены базового актива.",
    },
];

pub fn learn(input: impl BufRead, mut output: impl Write) -> io::Result<()> {
    let mut answers = input.lines();
    let mut correct = 0;
    let mut completed = 0;
    for lesson in LESSONS {
        writeln!(output, "{}", lesson.question)?;
        for (index, choice) in lesson.choices.iter().enumerate() {
            writeln!(output, "{}. {choice}", index + 1)?;
        }
        output.flush()?;
        let Some(answer) = read_answer(&mut answers, &mut output)? else {
            break;
        };
        completed += 1;
        if answer == lesson.correct {
            correct += 1;
            writeln!(output, "Верно. {}", lesson.explanation)?;
        } else {
            writeln!(output, "Ответ {}. {}", lesson.correct, lesson.explanation)?;
        }
    }
    writeln!(
        output,
        "Верно {correct}/{completed}. Всего заданий {}.",
        LESSONS.len()
    )
}

fn read_answer(
    input: &mut impl Iterator<Item = io::Result<String>>,
    output: &mut impl Write,
) -> io::Result<Option<usize>> {
    for line in input {
        let line = line?;
        match line.trim() {
            "q" | "quit" => return Ok(None),
            "1" => return Ok(Some(1)),
            "2" => return Ok(Some(2)),
            "3" => return Ok(Some(3)),
            _ => {
                writeln!(output, "Введите 1, 2 или 3. Для выхода введите q.")?;
                output.flush()?;
            }
        }
    }
    Ok(None)
}
