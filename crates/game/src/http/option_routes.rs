use super::{App, Failure, Reply, json};
use crate::option_round::{OptionRound, OptionRoundError, OptionTurn};

impl App {
    pub(super) fn start_options(&mut self) -> Result<Reply, Failure> {
        let id = self.last_id.checked_add(1).ok_or_else(Failure::server)?;
        let round = OptionRound::new(id)?;
        let reply = json(201, &round.view()?)?;
        self.option_rounds.insert(id, round);
        self.last_id = id;
        Ok(reply)
    }

    pub(super) fn option_round(&mut self, id: u32) -> Result<&mut OptionRound, Failure> {
        self.option_rounds.get_mut(&id).ok_or_else(Failure::round)
    }

    pub(super) fn play_options(&mut self, id: u32, turn: OptionTurn) -> Result<Reply, Failure> {
        let round = self.option_round(id)?;
        round.play(turn)?;
        json(200, &round.view()?)
    }
}

impl From<OptionRoundError> for Failure {
    fn from(error: OptionRoundError) -> Self {
        match error {
            OptionRoundError::StaleTurn => Self::new(409, "staleTurn", "Этот ход уже обработан."),
            OptionRoundError::Finished => Self::new(409, "finished", "Опционы уже исполнены."),
            OptionRoundError::InvalidOrder => Self::new(400, "order", "Проверьте параметры сделки."),
            OptionRoundError::PositionLimit => {
                Self::new(422, "positionLimit", "Общий лимит — четыре контракта.")
            }
            OptionRoundError::NoBid => Self::new(422, "noBid", "Нет положительной цены покупки."),
            OptionRoundError::InsufficientCollateral => {
                Self::new(422, "collateral", "Недостаточно денег или обеспечения.")
            }
            OptionRoundError::Engine => Self::server(),
        }
    }
}
