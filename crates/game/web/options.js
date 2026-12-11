"use strict";

const optionSession = "condor-option-round";
const baseUrl = "/api/options/round";
const actions = [...document.querySelectorAll("[data-option-action]")];
const seriesActions = [...document.querySelectorAll("[data-series-action]")];
const greekFormat = new Intl.NumberFormat("ru-RU", { maximumFractionDigits: 3 });
const contractName = { call: "Call", put: "Put" };
let optionState = null;
let pending = false;

function controls() {
  const active = !pending && !!optionState && !optionState.finished;
  element("new-option-round").disabled = pending;
  for (const button of actions) {
    const action = button.dataset.optionAction;
    let enabled = active;
    if (active && (action === "buyCall" || action === "buyPut")) {
      const quote = action === "buyCall" ? optionState.market.call : optionState.market.put;
      enabled = optionState.positionCount === 0 && optionState.cash >= quote.ask + optionState.feePerTrade;
    }
    if (active && (action === "sellCall" || action === "sellPut")) {
      const quote = action === "sellCall" ? optionState.market.call : optionState.market.put;
      const cash = optionState.cash + quote.bid - optionState.feePerTrade;
      enabled = optionState.positionCount === 0 && quote.bid > 0
        && cash >= optionState.shortMargin && cash - quote.mark >= optionState.shortMargin;
    }
    if (active && action === "close") enabled = optionState.positionCount === 1;
    button.disabled = !enabled;
  }
  seriesControls(active);
}

async function perform(task) {
  if (pending) return;
  setError();
  pending = true;
  controls();
  try {
    await task();
  } catch (error) {
    setError(error instanceof Error ? error.message : "Не удалось выполнить ход.");
  } finally {
    pending = false;
    controls();
  }
}

function show(round) {
  optionState = round;
  saveRound(optionSession, round);
  if (round.finished) {
    roundHistory.save({
      recordKey: round.recordKey,
      market: "Опционы · Волатильность и премия",
      pnl: round.pnl,
      drawdown: round.maxDrawdown,
    });
  }
  set("future", money(round.market.future * 100));
  set("volatility", round.market.days ? `${round.market.volatilityPercent}%` : "—");
  set("expiry", round.market.days ? `${round.market.days} дн.` : "Сегодня");
  set("turn-label", `Шаг ${round.turn} из ${round.turns}`);
  const timeline = element("timeline");
  timeline.max = round.turns;
  timeline.value = round.turn;
  const held = round.board.filter((row) => row.quantity !== 0);
  let positionName = "Без позиции";
  if (held.length === 1) {
    const row = held[0];
    const name = contractName[row.contract] + (row.strike === round.strike ? "" : " " + row.strike);
    positionName = (row.quantity < 0 ? "Шорт · " : "") + name
      + (Math.abs(row.quantity) === 1 ? "" : " · " + Math.abs(row.quantity));
  } else if (held.length > 1) {
    positionName = `Серий: ${held.length} · Контрактов: ${round.grossQuantity}`;
  }
  set("position", positionName);
  set("cash", money(round.cash));
  set("fee", money(round.feePerTrade));
  set("option-value", money(round.marketValue, true), round.marketValue);
  set("option-collateral", money(round.collateral));
  set("option-free-cash", money(round.freeCash), round.freeCash < 0 ? -1 : 0);
  set("option-free-equity", money(round.freeEquity), round.freeEquity < 0 ? -1 : 0);
  set("option-short-margin", money(round.shortMargin));
  set("equity", money(round.equity));
  set("pnl", money(round.pnl, true), round.pnl);
  set("drawdown", money(round.maxDrawdown));
  set("fees", money(round.fees));
  renderQuotes(round);
  renderSeries(round);
  renderHistory(round);
  renderAttribution(round);
  renderTrades(round);
  renderOutcome(round);
  controls();
}

function renderQuotes(round) {
  const cards = element("option-quotes");
  cards.replaceChildren();
  for (const kind of ["call", "put"]) {
    const quote = round.market[kind];
    const card = document.createElement("section");
    const header = document.createElement("h3");
    const premium = document.createElement("strong");
    const rows = document.createElement("dl");
    card.className = "option-quote";
    header.textContent = `${contractName[kind]} · ${round.strike} ₽`;
    premium.textContent = money(quote.mark);
    premium.className = "option-premium";
    premium.id = `${kind}-premium`;
    const greeks = quote.greeks;
    const values = [
      ["Bid", money(quote.bid)], ["Ask", money(quote.ask)],
      ["Внутренняя", money(quote.intrinsic)], ["Временная", money(quote.timeValue, true)],
      ["Дельта", greeks ? greekFormat.format(greeks.delta) : "—"],
      ["Гамма", greeks ? greekFormat.format(greeks.gamma) : "—"],
      ["Вега · 1 п.п.", greeks ? money(greeks.vegaPerPoint * 100, true) : "—"],
      ["Тета · день", greeks ? money(greeks.thetaPerDay * 100, true) : "—"],
      ["Ро · 1 п.п.", greeks ? money(greeks.rhoPerPoint * 100, true) : "—"],
    ];
    for (const [label, value] of values) {
      const line = document.createElement("div");
      const term = document.createElement("dt");
      const detail = document.createElement("dd");
      term.textContent = label;
      detail.textContent = value;
      line.append(term, detail);
      rows.append(line);
    }
    card.append(header, premium, rows);
    cards.append(card);
  }
}

function appendRow(table, values) {
  const row = table.insertRow();
  for (const value of values) row.insertCell().textContent = value;
}

function renderHistory(round) {
  const tape = element("option-history");
  tape.replaceChildren();
  round.history.forEach((frame, step) => {
    appendRow(tape, [
      step, money(frame.future * 100), frame.days ? `${frame.volatilityPercent}%` : "—",
      frame.days, money(frame.call.mark), money(frame.put.mark),
    ]);
  });
}

function renderAttribution(round) {
  element("option-attribution").hidden = !round.attribution;
  const rows = element("option-attribution-rows");
  rows.replaceChildren();
  if (!round.attribution) return;
  for (const kind of ["call", "put"]) {
    const factors = round.attribution[kind];
    const row = rows.insertRow();
    const label = document.createElement("th");
    label.scope = "row";
    label.textContent = contractName[kind];
    row.append(label);
    for (const factor of ["price", "time", "volatility", "total"]) {
      const value = factors[factor];
      const cell = row.insertCell();
      cell.textContent = money(value, true);
      cell.classList.toggle("positive", value > 0);
      cell.classList.toggle("negative", value < 0);
    }
  }
}

function selectedSeries() {
  const id = Number(element("option-series").value);
  return optionState?.board.find((row) => row.id === id);
}

function seriesControls(active) {
  element("option-series").disabled = !active;
  element("option-quantity").disabled = !active;
  const row = selectedSeries();
  const quantity = Number(element("option-quantity").value);
  for (const button of seriesActions) {
    let enabled = active && !!row;
    if (enabled && button.dataset.seriesAction === "closeSeries") {
      enabled = row.quantity !== 0;
    } else if (enabled) {
      const change = button.dataset.seriesAction === "buy" ? quantity : -quantity;
      const remaining = row.quantity + change;
      const gross = optionState.grossQuantity - Math.abs(row.quantity) + Math.abs(remaining);
      enabled = gross <= optionState.positionLimit
        && !(change < 0 && remaining < 0 && row.bid === 0);
    }
    button.disabled = !enabled;
  }
}

function renderSeries(round) {
  const rows = [...round.board].sort((a, b) => a.strike - b.strike || a.id - b.id);
  const table = element("series-rows");
  table.replaceChildren();
  const select = element("option-series");
  const previous = select.value || "1";
  select.replaceChildren();
  for (const row of rows) {
    const name = contractName[row.contract];
    const option = document.createElement("option");
    option.value = row.id;
    option.textContent = `${name} ${row.strike} ₽`;
    select.append(option);
    const g = row.greeks;
    appendRow(table, [
      name, row.strike, round.finished ? "—" : money(row.bid), round.finished ? "—" : money(row.ask),
      money(row.mark), row.quantity > 0 ? "+" + row.quantity : row.quantity,
      g ? greekFormat.format(g.delta) : "—", g ? greekFormat.format(g.gamma) : "—",
      g ? money(g.vegaPerPoint * 100, true) : "—",
      g ? money(g.thetaPerDay * 100, true) : "—",
      g ? money(g.rhoPerPoint * 100, true) : "—",
    ]);
  }
  select.value = previous;
  set("option-exposure", `${round.grossQuantity} / ${round.positionLimit}`);
}

function renderTrades(round) {
  const rows = element("option-trades");
  rows.replaceChildren();
  if (!round.trades.length) {
    const cell = rows.insertRow().insertCell();
    cell.className = "empty";
    cell.colSpan = 7;
    cell.textContent = "Пока нет операций.";
    return;
  }
  const actionName = {
    bought: "Покупка", sold: "Закрытие лонга", written: "Продажа (шорт)",
    covered: "Выкуп шорта", reversedLong: "Переворот в лонг", reversedShort: "Переворот в шорт",
    expired: "Экспирация", expiredShort: "Экспирация шорта",
  };
  for (const trade of round.trades) {
    appendRow(rows, [
      trade.step, `${contractName[trade.contract]} ${trade.strike}`, actionName[trade.kind],
      Math.abs(trade.quantity), money(trade.price), money(trade.cashDelta, true), money(trade.fee),
    ]);
  }
}

function renderOutcome(round) {
  const outcome = element("option-outcome");
  outcome.hidden = !round.finished;
  outcome.classList.toggle("won", round.pnl >= 0);
  if (!round.finished) return;

  const settlements = round.trades.filter((trade) =>
    trade.kind === "expired" || trade.kind === "expiredShort");
  let result = "К экспирации открытых позиций нет.";
  if (settlements.length === 1) {
    const trade = settlements[0];
    const name = contractName[trade.contract];
    if (trade.kind === "expired") {
      result = trade.cashDelta > 0
        ? `По ${name} начислено ${money(trade.cashDelta)}.`
        : `${name} истёк без выплаты.`;
    } else {
      result = trade.cashDelta < 0
        ? `По короткому ${name} списано ${money(-trade.cashDelta)}.`
        : `Короткий ${name} истёк без выплаты.`;
    }
  } else if (settlements.length > 1) {
    const net = settlements.reduce((sum, trade) => sum + trade.cashDelta, 0);
    result = `Исполнено серий: ${settlements.length}. Чистый расчёт: ${money(net, true)}.`;
  }
  set("outcome-detail", `${result} Итог ${money(round.pnl, true)}.`);
}

async function start() {
  show(await api(baseUrl, {}));
}

async function play(action, fields = {}) {
  const path = `${baseUrl}/${optionState.id}`;
  try {
    show(await api(`${path}/turn`, { turn: optionState.turn, action, ...fields }));
  } catch (error) {
    if (error.code === "staleTurn") show(await api(path));
    throw error;
  }
}

element("new-option-round").addEventListener("click", () => perform(start));
for (const button of actions) {
  button.addEventListener("click", () => perform(() => play(button.dataset.optionAction)));
}
for (const button of seriesActions) {
  button.addEventListener("click", () => {
    const action = button.dataset.seriesAction;
    const series = Number(element("option-series").value);
    const fields = action === "closeSeries" ? { series }
      : { series, quantity: Number(element("option-quantity").value) };
    perform(() => play(action, fields));
  });
}
element("option-series").addEventListener("change", controls);
element("option-quantity").addEventListener("change", controls);
perform(async () => {
  const saved = readSavedRound(optionSession);
  if (saved) {
    try {
      const restored = await api(`${baseUrl}/${saved.id}`);
      if (saved.recordKey === restored.recordKey) {
        show(restored);
        return;
      }
    } catch (error) {
      if (error.code !== "round") throw error;
    }
  }
  await start();
});
