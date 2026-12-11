"use strict";

const element = (id) => document.getElementById(id);
const buttons = [...document.querySelectorAll("[data-action]")];
const moneyFormat = new Intl.NumberFormat("ru-RU", {
  minimumFractionDigits: 2,
  maximumFractionDigits: 2,
});
const tickFormat = new Intl.NumberFormat("ru-RU", { maximumFractionDigits: 1 });
const tradePlural = new Intl.PluralRules("ru-RU");
const tradeNames = { one: "сделка", few: "сделки", many: "сделок", other: "сделки" };
const sessionKey = "condor-round";
const localDateFormat = new Intl.DateTimeFormat("ru-RU", { dateStyle: "medium" });
const utcDateFormat = new Intl.DateTimeFormat("ru-RU", { dateStyle: "medium", timeZone: "UTC" });
let historyVisible = 10;
let state = null;
let quantity = 1;
let pending = false;
let missionList = [];
let chartMetric = "price";

function money(amount, signed = false) {
  const sign = amount < 0 ? "−" : signed && amount > 0 ? "+" : "";
  return `${sign}${moneyFormat.format(Math.abs(amount) / 100)} ₽`;
}

function mark(amount) {
  return tickFormat.format(amount);
}

function set(id, text, direction = 0) {
  const node = element(id);
  node.textContent = text;
  node.classList.toggle("positive", direction > 0);
  node.classList.toggle("negative", direction < 0);
}

function setError(message = "") {
  const node = element("error");
  node.textContent = message;
  node.hidden = !message;
}

async function api(url, data) {
  const response = await fetch(url, data === undefined ? undefined : {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(data),
  });
  const result = await response.json();
  if (!response.ok) {
    const error = new Error(result.message || "Не удалось выполнить команду.");
    error.code = result.code;
    throw error;
  }
  return result;
}

function readSavedRound() {
  try {
    const saved = JSON.parse(sessionStorage.getItem(sessionKey));
    if (Number.isInteger(saved) && saved > 0) return { id: saved, recordKey: null };
    if (Number.isInteger(saved?.id) && saved.id > 0 && typeof saved.recordKey === "string") {
      return saved;
    }
    return null;
  } catch {
    return null;
  }
}

function saveRound(round) {
  try {
    sessionStorage.setItem(sessionKey, JSON.stringify({ id: round.id, recordKey: round.recordKey }));
  } catch {
    // The round is still playable when browser storage is disabled.
  }
}

function applyState(round) {
  const newRound = state?.id !== round.id;
  state = round;
  saveRound(round);
  if (roundHistory.save(round)) renderHistory();
  makeQuantityControls(round.positionLimit);
  if (newRound) {
    element("scenario").value = round.mission.id;
    updateSeedField();
  }
  render();
}

async function handle(task) {
  if (pending) return;
  setError();
  pending = true;
  renderControls();
  try {
    await task();
  } catch (error) {
    setError(error instanceof Error ? error.message : "Не удалось выполнить команду.");
  } finally {
    pending = false;
    renderControls();
  }
}

async function start(mission, seed = null) {
  const command = seed === null ? { mission } : { mission, seed };
  enterRound(await api("/api/round", command));
}

function enterRound(round) {
  quantity = 1;
  element("seed").value = "";
  applyState(round);
  const radio = element("quantity-options").querySelector("input");
  if (radio) radio.checked = true;
}

async function play(action) {
  if (!state || state.outcome !== "inPlay") return;
  const roundPath = `/api/round/${state.id}`;
  try {
    applyState(await api(`${roundPath}/turn`, { action, quantity, turn: state.turn }));
  } catch (error) {
    if (error.code !== "positionLimit" && error.code !== "rejected") {
      try {
        applyState(await api(roundPath));
      } catch {
        // Keep the last known state if the connection is unavailable.
      }
    }
    throw error;
  }
}

function makeQuantityControls(limit) {
  const container = element("quantity-options");
  if (container.children.length === limit) return;
  container.replaceChildren();
  for (let count = 1; count <= limit; count += 1) {
    const label = document.createElement("label");
    const input = document.createElement("input");
    const text = document.createElement("span");
    input.type = "radio";
    input.name = "quantity";
    input.value = count;
    input.checked = count === quantity;
    text.textContent = count;
    input.addEventListener("change", () => {
      quantity = count;
      renderControls();
    });
    label.append(input, text);
    container.append(label);
  }
}

function updateSeedField() {
  const id = element("scenario").value;
  const mission = missionList.find((candidate) => candidate.id === id);
  element("seed-field").hidden = !mission?.supportsReplay;
  renderControls();
}

function selectedSeed() {
  if (element("seed-field").hidden) return null;
  const code = element("seed").value;
  if (!code) return null;
  const seed = Number(code);
  if (!Number.isInteger(seed) || seed < 0 || seed > 4294967295) {
    throw new Error("Код повтора должен быть числом от 0 до 4 294 967 295.");
  }
  return seed;
}

function renderControls() {
  const ended = !state || state.outcome !== "inPlay";
  element("new-round").disabled = pending || missionList.length === 0;
  element("scenario").disabled = pending || missionList.length === 0;
  element("seed").disabled = pending || element("seed-field").hidden;
  element("replay-round").disabled = pending || !state?.debrief;
  element("tutorial-next").disabled = pending || !state?.debrief;
  element("quantity-controls").disabled = pending || ended;
  element("chart-price").disabled = !state;
  element("chart-equity").disabled = !state;
  for (const button of buttons) {
    let disabled = pending || ended;
    if (!disabled) {
      switch (button.dataset.action) {
        case "buy":
          disabled = state.position + quantity > state.positionLimit;
          break;
        case "sell":
          disabled = state.position - quantity < -state.positionLimit;
          break;
        case "close":
          disabled = state.position === 0;
          break;
      }
    }
    button.disabled = disabled;
  }
}

function render() {
  if (!state) return;
  const { mission, position, samples, turn } = state;
  const change = state.price - samples[Math.max(0, samples.length - 2)].price;
  set("mission-title", mission.name);
  set("mission-description", mission.description);
  element("daily-period").hidden = !mission.daily;
  if (mission.daily) set("daily-period", `Рынок на ${utcDateFormat.format(state.dailyDay * 86400000)} · UTC`);
  renderTutorial();
  set("turn-label", `Шаг ${turn} из ${mission.turns}`);
  const timeline = element("timeline");
  timeline.max = mission.turns;
  timeline.value = turn;
  set("price", mark(state.price));
  set("price-change", turn ? `${change > 0 ? "+" : ""}${mark(change)} тик.` : "Старт");
  element("price-change").classList.toggle("positive", turn > 0 && change > 0);
  element("price-change").classList.toggle("negative", turn > 0 && change < 0);
  set("bid", mark(state.bid));
  set("ask", mark(state.ask));
  set("position", position === 0 ? "Без позиции" : `${position > 0 ? "Лонг" : "Шорт"} · ${Math.abs(position)}`, position);
  set("cash", money(state.cash));
  set("collateral", money(state.collateral));
  renderRisk();
  set("fee", money(state.feePerContract));
  set("equity", money(state.equity));
  set("pnl", money(state.pnl, true), state.pnl);
  set("pnl-goal", `Цель ${money(mission.target, true)}`);
  set("drawdown", money(state.maxDrawdown), state.maxDrawdown > mission.drawdown ? -1 : 0);
  set("drawdown-limit", `Лимит ${money(mission.drawdown)}`);
  set("fees", money(state.fees));
  renderOutcome();
  renderComparison();
  renderBenchmarks();
  renderTrades();
  drawChart();
  renderControls();
}

function renderRisk() {
  const risk = state.risk;
  element("risk-panel").hidden = !risk;
  if (!risk) return;
  set("risk-margin", money(risk.marginPerContract));
  set("risk-free", money(risk.free), risk.free < 0 ? -1 : 0);
  set("risk-maintenance", money(risk.maintenance));
  const labels = {
    healthy: "Достаточно",
    deficit: "Дефицит ГО",
    maintenanceBreach: "Ниже минимума",
    insolvent: "Отрицательный капитал",
  };
  set("risk-status", labels[risk.status], risk.status === "healthy" ? 1 : -1);
  const warning = element("risk-liquidation");
  warning.hidden = !risk.lastTrigger;
  if (risk.lastTrigger) {
    warning.textContent = `Принудительно закрыто контрактов: ${risk.forcedContracts}. При последнем срабатывании капитал ${money(risk.lastTrigger.equity)} был ниже минимальной маржи ${money(risk.lastTrigger.maintenance)}.`;
  }
}

function renderTutorial() {
  const guide = element("tutorial-guide");
  guide.hidden = !state.mission.tutorial || !!state.debrief;
  if (guide.hidden) return;
  const hints = [
    "Выбери один контракт и нажми «Купить». Сделка пройдёт по Ask с комиссией.",
    "Посмотри, как новый тик изменил капитал, и пропусти ход.",
    "Закрой позицию, чтобы зафиксировать результат по Bid. Если позиции нет, пропусти ход.",
  ];
  guide.textContent = hints[state.turn];
}

function renderHistory() {
  const results = roundHistory.read();
  element("history-count").textContent = results.length;
  element("history-more").hidden = results.length <= historyVisible;
  const table = element("history-rows");
  table.replaceChildren();
  if (results.length === 0) {
    const cell = table.insertRow().insertCell();
    cell.className = "empty";
    cell.colSpan = 4;
    cell.textContent = "Пока нет завершённых раундов.";
    return;
  }
  for (const result of results.slice(0, historyVisible)) {
    const row = table.insertRow();
    const market = row.insertCell();
    market.textContent = result.market;
    if (result.day !== null || result.seed !== null) {
      const detail = document.createElement("small");
      detail.textContent = result.day !== null
        ? `${utcDateFormat.format(result.day * 86400000)} UTC`
        : `Код ${result.seed}`;
      market.append(detail);
    }
    const profit = row.insertCell();
    profit.textContent = money(result.pnl, true);
    profit.classList.toggle("positive", result.pnl > 0);
    profit.classList.toggle("negative", result.pnl < 0);
    row.insertCell().textContent = money(result.drawdown);
    row.insertCell().textContent = localDateFormat.format(result.finishedAt);
  }
}

function renderOutcome() {
  const debrief = state.debrief;
  const outcome = element("outcome");
  outcome.hidden = !debrief;
  outcome.classList.toggle("won", state.outcome === "won");
  const hasCode = Number.isInteger(state.replaySeed);
  element("replay-result").hidden = !debrief;
  element("tutorial-next").hidden = !debrief || !state.mission.tutorial;
  element("replay-code-label").hidden = !hasCode;
  if (hasCode) set("replay-code", String(state.replaySeed));
  if (!debrief) return;

  set("outcome-title", state.outcome === "won" ? "Цель выполнена" : "Цель не выполнена");
  set("outcome-detail", `Итог ${money(state.pnl, true)}. Раунд завершён, позиция закрыта.`);
  const profitStatus = debrief.profitReached ? "Выполнена" : "Не выполнена";
  const drawdownStatus = debrief.drawdownWithinLimit ? "Соблюдён" : "Превышен";
  set("profit-condition", profitStatus, debrief.profitReached ? 1 : -1);
  set("drawdown-condition", drawdownStatus, debrief.drawdownWithinLimit ? 1 : -1);
  set("gross-pnl", money(debrief.pnlBeforeCosts, true), debrief.pnlBeforeCosts);
  set("spread-cost", money(-debrief.spreadCost, true), -debrief.spreadCost);
  set("debrief-fees", money(-debrief.fees, true), -debrief.fees);

  const decline = debrief.worstDrawdown;
  element("review-chart").hidden = !decline;
  if (decline) {
    const { peakStep, peakEquity, troughStep, troughEquity } = decline;
    const steps = peakStep === troughStep ? `Шаг ${peakStep}` : `Шаги ${peakStep}–${troughStep}`;
    set("drawdown-window", `${steps}. Капитал снизился с ${money(peakEquity)} до ${money(troughEquity)}.`);
  } else {
    set("drawdown-window", "Капитал ни разу не опустился ниже предыдущего пика.");
  }
}

function renderComparison() {
  const comparison = state.comparison;
  element("comparison").hidden = !comparison;
  if (!comparison) return;

  const table = element("comparison-metrics");
  table.replaceChildren();
  const metrics = [
    ["Результат", "pnl"],
    ["Просадка", "maxDrawdown"],
    ["Издержки", "costs"],
  ];
  for (const [label, key] of metrics) {
    const row = table.insertRow();
    const heading = document.createElement("th");
    heading.scope = "row";
    heading.textContent = label;
    row.append(heading);
    const previous = comparison.previous.metrics[key];
    const current = comparison.current[key];
    const delta = current - previous;
    const profitMetric = key === "pnl";
    row.insertCell().textContent = money(previous, profitMetric);
    row.insertCell().textContent = money(current, profitMetric);
    const difference = row.insertCell();
    difference.textContent = money(delta, true);
    const improvement = profitMetric ? delta : -delta;
    difference.classList.toggle("positive", improvement > 0);
    difference.classList.toggle("negative", improvement < 0);
  }
}

function renderBenchmarks() {
  const benchmarks = state.benchmarks;
  element("benchmarks").hidden = !benchmarks;
  if (!benchmarks) return;

  const table = element("benchmark-metrics");
  table.replaceChildren();
  const labels = {
    player: "Ваша попытка",
    noTrade: "Без сделок",
    buyHold: "Лонг · 1 контракт",
    sellHold: "Шорт · 1 контракт",
  };
  for (const result of benchmarks) {
    const row = table.insertRow();
    const heading = document.createElement("th");
    heading.scope = "row";
    heading.textContent = labels[result.strategy];
    row.append(heading);
    const pnl = row.insertCell();
    pnl.textContent = money(result.pnl, true);
    pnl.classList.toggle("positive", result.pnl > 0);
    pnl.classList.toggle("negative", result.pnl < 0);
    row.insertCell().textContent = money(result.maxDrawdown);
    row.insertCell().textContent = money(result.costs);
    const goal = row.insertCell();
    goal.textContent = result.won ? "Выполнена" : "Не выполнена";
    goal.className = result.won ? "positive" : "negative";
  }
}

function renderTrades() {
  const rows = [...state.trades].reverse();
  set("trade-count", `${rows.length} ${tradeNames[tradePlural.select(rows.length)]}`);
  const table = element("trades");
  table.replaceChildren();
  if (!rows.length) {
    const cell = table.insertRow().insertCell();
    cell.className = "empty";
    cell.colSpan = 6;
    cell.textContent = "Пока нет исполнений.";
    return;
  }
  for (const trade of rows) {
    const row = table.insertRow();
    const values = [trade.step, trade.side === "buy" ? "Покупка" : "Продажа", mark(trade.price), trade.quantity, money(trade.fee), money(trade.realized, true)];
    values.forEach((value, index) => {
      const cell = row.insertCell();
      cell.textContent = value;
      if (index === 1) cell.className = trade.side === "buy" ? "positive" : "negative";
    });
  }
}

function drawChart() {
  const canvas = element("chart");
  if (!state) return;
  const ctx = canvas.getContext("2d");
  if (!ctx) return;
  const { width, height } = canvas.getBoundingClientRect();
  if (width < 2 || height < 2) return;
  const ratio = Math.min(window.devicePixelRatio || 1, 2);
  canvas.width = Math.round(width * ratio);
  canvas.height = Math.round(height * ratio);
  ctx.setTransform(ratio, 0, 0, ratio, 0, 0);
  const left = 9;
  const right = width - 36;
  const top = 14;
  const bottom = height - 23;
  const equityChart = chartMetric === "equity";
  const values = state.samples.map((sample) => equityChart ? sample.equity / 100 : sample.price);
  const decline = equityChart ? state.debrief?.worstDrawdown : null;
  const previous = equityChart ? state.comparison?.previous.equity.map((value) => value / 100) : null;
  element("comparison-legend").hidden = !previous;
  const extremes = previous ? [...values, ...previous] : [...values];
  if (decline) extremes.push(decline.peakEquity / 100, decline.troughEquity / 100);
  const min = Math.min(...extremes);
  const max = Math.max(...extremes);
  const stride = Math.max(2, Math.ceil((max - min + 4) / 5));
  const low = Math.floor((min - 2) / stride) * stride;
  const high = Math.ceil((max + 2) / stride) * stride;
  const x = (turn) => left + (right - left) * turn / state.mission.turns;
  const y = (value) => bottom - (bottom - top) * (value - low) / (high - low);
  const lastX = x(state.turn);
  ctx.fillStyle = "#191d14";
  ctx.fillRect(lastX, top, right - lastX, bottom - top);
  if (decline) {
    const begin = x(decline.peakStep);
    const end = x(decline.troughStep);
    ctx.fillStyle = "rgba(243, 160, 148, .10)";
    ctx.fillRect(begin - 1, top, Math.max(2, end - begin + 2), bottom - top);
  }
  drawGrid(ctx, { left, right, top, bottom, low, high, stride, x, y });
  drawSeries(ctx, values, x, y, bottom);
  if (previous) drawPrevious(ctx, previous, x, y);
  if (decline) drawDecline(ctx, decline, x, y);
  const title = equityChart ? "Капитал, рубли" : "Котировка фьючерса";
  const comparisonLabel = previous ? " Две попытки." : "";
  canvas.setAttribute("aria-label", `${title}, шаг ${state.turn}. Минимум ${mark(min)}, максимум ${mark(max)}.${comparisonLabel}`);
}

function traceSeries(ctx, values, x, y) {
  ctx.beginPath();
  values.forEach((value, turn) => {
    if (turn === 0) ctx.moveTo(x(turn), y(value));
    else ctx.lineTo(x(turn), y(value));
  });
}

function drawPrevious(ctx, values, x, y) {
  ctx.strokeStyle = "#a9b39d";
  ctx.lineWidth = 1.6;
  ctx.setLineDash([5, 4]);
  traceSeries(ctx, values, x, y);
  ctx.stroke();
  ctx.setLineDash([]);
}

function drawDecline(ctx, decline, x, y) {
  const peak = [x(decline.peakStep), y(decline.peakEquity / 100)];
  const trough = [x(decline.troughStep), y(decline.troughEquity / 100)];
  ctx.strokeStyle = "#f3a094";
  ctx.lineWidth = 1.5;
  ctx.setLineDash([4, 3]);
  ctx.beginPath();
  ctx.moveTo(...peak);
  ctx.lineTo(...trough);
  ctx.stroke();
  ctx.setLineDash([]);
  for (const point of [peak, trough]) {
    ctx.beginPath();
    ctx.arc(...point, 3.5, 0, Math.PI * 2);
    ctx.fillStyle = "#f3a094";
    ctx.fill();
  }
}

function drawGrid(ctx, grid) {
  const { left, right, top, bottom, low, high, stride, x, y } = grid;
  ctx.font = "11px Consolas, monospace";
  ctx.lineWidth = 1;
  ctx.textBaseline = "middle";
  ctx.textAlign = "left";
  ctx.fillStyle = "#a9b39d";
  ctx.strokeStyle = "#343a2b";
  for (let price = low; price <= high; price += stride) {
    const line = y(price);
    ctx.beginPath();
    ctx.moveTo(left, line);
    ctx.lineTo(right, line);
    ctx.stroke();
    ctx.fillText(mark(price), right + 7, line);
  }
  const timestampStride = state.mission.turns > 10 ? (right - left < 350 ? 4 : 2) : 1;
  ctx.textAlign = "center";
  for (let turn = 0; turn <= state.mission.turns; turn += timestampStride) {
    const line = x(turn);
    ctx.beginPath();
    ctx.moveTo(line, top);
    ctx.lineTo(line, bottom);
    ctx.stroke();
    ctx.fillText(String(turn), line, bottom + 14);
  }
}

function drawSeries(ctx, prices, x, y, bottom) {
  const last = prices.length - 1;
  const top = y(Math.max(...prices));
  if (last > 0) {
    const gradient = ctx.createLinearGradient(0, top, 0, bottom);
    gradient.addColorStop(0, "rgba(211, 242, 140, .23)");
    gradient.addColorStop(1, "rgba(211, 242, 140, .01)");
    traceSeries(ctx, prices, x, y);
    ctx.lineTo(x(last), bottom);
    ctx.lineTo(x(0), bottom);
    ctx.closePath();
    ctx.fillStyle = gradient;
    ctx.fill();
    traceSeries(ctx, prices, x, y);
    ctx.lineWidth = 2.4;
    ctx.lineJoin = "round";
    ctx.strokeStyle = "#d3f28c";
    ctx.stroke();
  }
  ctx.beginPath();
  ctx.arc(x(last), y(prices[last]), 4.5, 0, Math.PI * 2);
  ctx.fillStyle = "#d3f28c";
  ctx.fill();
  ctx.strokeStyle = "#242f19";
  ctx.lineWidth = 1.6;
  ctx.stroke();
}

element("start-round").addEventListener("submit", (event) => {
  event.preventDefault();
  handle(() => start(element("scenario").value, selectedSeed()));
});
element("scenario").addEventListener("change", updateSeedField);
element("tutorial-next").addEventListener("click", () => handle(() => start("daily")));
element("history-more").addEventListener("click", () => {
  historyVisible += 10;
  renderHistory();
});
window.addEventListener("storage", (event) => {
  if (roundHistory.tracks(event)) renderHistory();
});
renderHistory();

element("replay-round").addEventListener("click", () => {
  if (state?.debrief) {
    handle(async () => enterRound(await api(`/api/round/${state.id}/replay`, {})));
  }
});
for (const button of buttons) {
  button.addEventListener("click", () => handle(() => play(button.dataset.action)));
}
function showChart(metric) {
  chartMetric = metric;
  element("chart-price").setAttribute("aria-pressed", String(metric === "price"));
  element("chart-equity").setAttribute("aria-pressed", String(metric === "equity"));
  drawChart();
}

element("chart-price").addEventListener("click", () => showChart("price"));
element("chart-equity").addEventListener("click", () => showChart("equity"));
function focusEquityChart() {
  showChart("equity");
  element("market-title").scrollIntoView({ block: "start" });
  element("chart-equity").focus({ preventScroll: true });
}

element("review-chart").addEventListener("click", focusEquityChart);
element("comparison-chart").addEventListener("click", focusEquityChart);

new ResizeObserver(drawChart).observe(element("chart"));

handle(async () => {
  missionList = await api("/api/missions");
  const options = missionList.map((mission) => new Option(mission.name, mission.id));
  element("scenario").replaceChildren(...options);
  const saved = readSavedRound();
  if (saved) {
    try {
      const restored = await api(`/api/round/${saved.id}`);
      if (saved.recordKey === null || saved.recordKey === restored.recordKey) {
        applyState(restored);
        return;
      }
    } catch (error) {
      if (error.code !== "round") throw error;
    }
  }
  const tutorial = missionList.find((mission) => mission.tutorial);
  await start(roundHistory.read().length === 0 && tutorial ? tutorial.id : missionList[0].id);
});
