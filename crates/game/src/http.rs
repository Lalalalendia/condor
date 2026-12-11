use crate::option_round::{Error as OptionError, OptionRound, Turn as OptionTurn};
use crate::round::{Round, RoundError, Turn};
use crate::scenario::MISSIONS;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::collections::BTreeMap;
use std::hash::{BuildHasher, RandomState};
use std::io::{Cursor, Read};
use std::net::SocketAddr;
use std::time::SystemTime;
use tiny_http::{Header, Method, Request, Response, Server, StatusCode};

type Reply = Response<Cursor<Vec<u8>>>;
const MAX_BODY_BYTES: u64 = 4096;

pub fn serve(server: &Server, address: SocketAddr) {
    let ip_host = address.to_string();
    let local_host = format!("localhost:{}", address.port());
    let mut app = App::default();
    for mut request in server.incoming_requests() {
        let reply = if request.headers().iter().any(|header| {
            let value = header.value.as_str();
            header.field.equiv("Host")
                && ([ip_host.as_str(), local_host.as_str()].contains(&value)
                    || (address.port() == 80 && ["127.0.0.1", "localhost"].contains(&value)))
        }) {
            app.handle(&mut request)
        } else {
            Failure::new(400, "host", "Откройте игру по адресу локального сервера.").reply()
        };
        let _ = request.respond(reply);
    }
}

#[derive(Default)]
struct App {
    rounds: BTreeMap<u32, Round>,
    option_rounds: BTreeMap<u32, OptionRound>,
    last_id: u32,
    seeds: RandomState,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NewRound {
    mission: String,
    seed: Option<u32>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EmptyCommand {}

impl App {
    fn handle(&mut self, request: &mut Request) -> Reply {
        self.route(request).unwrap_or_else(Failure::reply)
    }

    fn route(&mut self, request: &mut Request) -> Result<Reply, Failure> {
        let path: Vec<_> = request.url().split('/').collect();
        match (request.method(), path.as_slice()) {
            (Method::Get, ["", ""]) => Ok(asset(
                "text/html; charset=utf-8",
                include_bytes!("../web/index.html"),
            )),
            (Method::Get, ["", "options"]) => Ok(asset(
                "text/html; charset=utf-8",
                include_bytes!("../web/options.html"),
            )),
            (Method::Get, ["", "options.js"]) => Ok(asset(
                "text/javascript; charset=utf-8",
                include_bytes!("../web/options.js"),
            )),
            (Method::Get, ["", "local-game.js"]) => Ok(asset(
                "text/javascript; charset=utf-8",
                include_bytes!("../web/local-game.js"),
            )),
            (Method::Get, ["", "game.css"]) => Ok(asset(
                "text/css; charset=utf-8",
                include_bytes!("../web/game.css"),
            )),
            (Method::Get, ["", "game.js"]) => Ok(asset(
                "text/javascript; charset=utf-8",
                include_bytes!("../web/game.js"),
            )),
            (Method::Get, ["", "round-history.js"]) => Ok(asset(
                "text/javascript; charset=utf-8",
                include_bytes!("../web/round-history.js"),
            )),
            (Method::Get, ["", "favicon.ico"]) => Ok(reply(204, "image/x-icon", Vec::new())),
            (Method::Get, ["", "api", "missions"]) => {
                let missions: Vec<_> = MISSIONS.iter().map(|mission| mission.info()).collect();
                json(200, &missions)
            }
            (Method::Post, ["", "api", "round"]) => self.start(read_json(request)?),
            (Method::Get, ["", "api", "round", id]) => {
                let round = self.round(parse_id(id)?)?;
                json(200, &round.view()?)
            }
            (Method::Post, ["", "api", "round", id, "replay"]) => {
                let id = parse_id(id)?;
                let EmptyCommand {} = read_json(request)?;
                self.repeat(id)
            }
            (Method::Post, ["", "api", "round", id, "turn"]) => {
                let id = parse_id(id)?;
                let turn: Turn = read_json(request)?;
                let round = self.round(id)?;
                round.play(turn)?;
                json(200, &round.view()?)
            }
            (Method::Post, ["", "api", "options", "round"]) => {
                let EmptyCommand {} = read_json(request)?;
                self.start_option()
            }
            (Method::Get, ["", "api", "options", "round", id]) => {
                let round = self.option_round(parse_id(id)?)?;
                json(200, &round.view()?)
            }
            (Method::Post, ["", "api", "options", "round", id, "turn"]) => {
                let id = parse_id(id)?;
                let turn: OptionTurn = read_json(request)?;
                let round = self.option_round(id)?;
                round.play(turn)?;
                json(200, &round.view()?)
            }
            _ => Err(Failure::new(404, "notFound", "Адрес не найден.")),
        }
    }

    fn start(&mut self, command: NewRound) -> Result<Reply, Failure> {
        let mission = MISSIONS
            .iter()
            .find(|mission| mission.id == command.mission)
            .ok_or_else(|| Failure::new(404, "mission", "Такого сценария нет."))?;
        let id = self.last_id.checked_add(1).ok_or_else(Failure::server)?;
        let seed = match (mission.supports_replay(), command.seed) {
            (true, Some(seed)) => seed,
            (true, None) => self.seeds.hash_one(id) as u32,
            (false, None) if mission.is_daily() => {
                crate::day::day_at(SystemTime::now()).ok_or_else(Failure::server)?
            }
            (false, None) => 0,
            (false, Some(_)) => {
                return Err(Failure::new(
                    400,
                    "seed",
                    "Код повтора доступен для переменного рынка.",
                ));
            }
        };
        let round = Round::new(id, mission, seed)?;
        self.store_round(id, round)
    }

    fn repeat(&mut self, source: u32) -> Result<Reply, Failure> {
        let id = self.last_id.checked_add(1).ok_or_else(Failure::server)?;
        let round = self.round(source)?.repeat(id)?;
        self.store_round(id, round)
    }

    fn store_round(&mut self, id: u32, round: Round) -> Result<Reply, Failure> {
        let reply = json(201, &round.view()?)?;
        self.rounds.insert(id, round);
        self.last_id = id;
        Ok(reply)
    }

    fn start_option(&mut self) -> Result<Reply, Failure> {
        let id = self.last_id.checked_add(1).ok_or_else(Failure::server)?;
        let round = OptionRound::new(id)?;
        let reply = json(201, &round.view()?)?;
        self.option_rounds.insert(id, round);
        self.last_id = id;
        Ok(reply)
    }

    fn option_round(&mut self, id: u32) -> Result<&mut OptionRound, Failure> {
        self.option_rounds.get_mut(&id).ok_or_else(Failure::round)
    }

    fn round(&mut self, id: u32) -> Result<&mut Round, Failure> {
        self.rounds.get_mut(&id).ok_or_else(Failure::round)
    }
}

fn parse_id(text: &str) -> Result<u32, Failure> {
    text.parse().map_err(|_| Failure::round())
}

fn read_json<T: DeserializeOwned>(request: &mut Request) -> Result<T, Failure> {
    let is_json = request.headers().iter().any(|header| {
        header.field.equiv("Content-Type")
            && header
                .value
                .as_str()
                .split(';')
                .next()
                .is_some_and(|value| value.trim().eq_ignore_ascii_case("application/json"))
    });
    if !is_json {
        return Err(Failure::new(415, "contentType", "Ожидается запрос JSON."));
    }
    let mut body = Vec::new();
    request
        .as_reader()
        .take(MAX_BODY_BYTES + 1)
        .read_to_end(&mut body)
        .map_err(|_| Failure::new(400, "body", "Запрос не удалось прочитать."))?;
    if body.len() as u64 > MAX_BODY_BYTES {
        return Err(Failure::new(413, "body", "Запрос слишком большой."));
    }
    serde_json::from_slice(&body)
        .map_err(|_| Failure::new(400, "body", "Проверьте параметры команды."))
}

fn json(code: u16, value: &impl Serialize) -> Result<Reply, Failure> {
    let body = serde_json::to_vec(value).map_err(|_| Failure::server())?;
    Ok(reply(code, "application/json; charset=utf-8", body))
}

fn asset(content_type: &'static str, bytes: &[u8]) -> Reply {
    reply(200, content_type, bytes.to_vec())
}

fn reply(code: u16, content_type: &'static str, body: Vec<u8>) -> Reply {
    Response::from_data(body)
        .with_status_code(StatusCode(code))
        .with_header(header("Content-Type", content_type))
        .with_header(header("Cache-Control", "no-store"))
        .with_header(header("X-Content-Type-Options", "nosniff"))
        .with_header(header(
            "Content-Security-Policy",
            "default-src 'self'; frame-ancestors 'none'; base-uri 'none'",
        ))
}

fn header(name: &'static str, value: &'static str) -> Header {
    Header::from_bytes(name.as_bytes(), value.as_bytes()).expect("static HTTP header")
}

#[derive(Serialize)]
struct Failure {
    #[serde(skip)]
    status: u16,
    code: &'static str,
    message: &'static str,
}

impl Failure {
    fn new(status: u16, code: &'static str, message: &'static str) -> Self {
        Self {
            status,
            code,
            message,
        }
    }

    fn server() -> Self {
        Self::new(500, "engine", "Раунд не удалось обработать.")
    }

    fn round() -> Self {
        Self::new(404, "round", "Раунд не найден. Начните новый.")
    }

    fn reply(self) -> Reply {
        let body = serde_json::to_vec(&self).expect("static error is serializable");
        reply(self.status, "application/json; charset=utf-8", body)
    }
}

impl From<RoundError> for Failure {
    fn from(error: RoundError) -> Self {
        match error {
            RoundError::StaleTurn => Self::new(409, "staleTurn", "Этот ход уже обработан."),
            RoundError::Finished => Self::new(409, "finished", "Раунд уже завершён."),
            RoundError::ReplayUnavailable => {
                Self::new(409, "replayUnavailable", "Сначала завершите раунд.")
            }
            RoundError::InvalidQuantity => {
                Self::new(400, "quantity", "Укажите от одного до четырёх контрактов.")
            }
            RoundError::PositionLimit => Self::new(
                422,
                "positionLimit",
                "Лимит открытой позиции — четыре контракта.",
            ),
            RoundError::Rejected => Self::new(
                422,
                "rejected",
                "Движок отклонил заявку. Проверьте доступные средства.",
            ),
            RoundError::Engine => Self::server(),
        }
    }
}

impl From<OptionError> for Failure {
    fn from(error: OptionError) -> Self {
        match error {
            OptionError::StaleTurn => RoundError::StaleTurn.into(),
            OptionError::Finished => RoundError::Finished.into(),
            OptionError::PositionOpen => {
                Self::new(422, "positionOpen", "Сначала закройте текущую позицию.")
            }
            OptionError::NoPosition => Self::new(422, "noPosition", "Нет позиции для закрытия."),
            OptionError::InsufficientCash => {
                Self::new(422, "cash", "Недостаточно денег на премию и комиссию.")
            }
            OptionError::NoBid => Self::new(422, "noBid", "Нет положительной цены покупки."),
            OptionError::InsufficientCollateral => {
                Self::new(422, "collateral", "Недостаточно денег или обеспечения.")
            }
            OptionError::InvalidOrder => Self::new(400, "order", "Проверьте параметры сделки."),
            OptionError::PositionLimit => {
                Self::new(422, "positionLimit", "Общий лимит — четыре контракта.")
            }
            OptionError::Overflow | OptionError::Pricing => Self::server(),
        }
    }
}
