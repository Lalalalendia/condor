"use strict";

const assert = require("node:assert/strict");
const { spawn } = require("node:child_process");
const { once } = require("node:events");
const { createInterface } = require("node:readline");
const { chromium } = require("playwright-core");

async function startServer(port = "0") {
  const server = spawn("./target/debug/condor-game", ["--port", port], {
    stdio: ["ignore", "pipe", "inherit"],
  });
  const stdout = createInterface({ input: server.stdout });
  try {
    const [url] = await once(stdout, "line", { signal: AbortSignal.timeout(5000) });
    return { server, url };
  } catch (error) {
    server.kill();
    throw error;
  } finally {
    stdout.close();
  }
}

async function stopServer(server) {
  if (server.exitCode !== null || server.signalCode !== null) return;
  const exited = once(server, "exit");
  server.kill();
  await exited;
}

async function smoke() {
  let { server, url } = await startServer();
  let browser;
  try {
    browser = await chromium.launch({ channel: "chrome", headless: true });
    const page = await browser.newPage({ viewport: { width: 1440, height: 900 } });
    const errors = [];
    page.on("pageerror", (error) => errors.push(error.message));
    await page.goto(url);

    const turnText = (turn) => page.getByText(`Шаг ${turn} из 14`, { exact: true });
    const waitRound = async (from) => {
      for (let turn = from; turn <= 14; turn += 1) {
        await page.getByRole("button", { name: "Пропустить ход" }).click();
        await turnText(turn).waitFor();
      }
    };
    await page.getByRole("heading", { name: "Первый раунд" }).waitFor();
    assert.match(await page.locator("#tutorial-guide").textContent(), /один контракт/);
    await page.getByRole("button", { name: "Купить", exact: true }).click();
    await page.getByText("Шаг 1 из 3", { exact: true }).waitFor();
    await page.getByRole("button", { name: "Пропустить ход" }).click();
    await page.getByText("Шаг 2 из 3", { exact: true }).waitFor();
    await page.getByRole("button", { name: "Закрыть позицию" }).click();
    await page.getByRole("heading", { name: "Цель выполнена" }).waitFor();
    assert.equal(await page.locator("#history-count").textContent(), "1");

    await page.getByRole("button", { name: "Ежедневный рынок", exact: true }).click();
    await page.getByRole("heading", { name: "Ежедневный рынок" }).waitFor();
    assert.match(await page.locator("#daily-period").textContent(), /UTC/);
    await waitRound(1);
    assert.equal(await page.locator("#history-count").textContent(), "2");
    await page.locator("#scenario").selectOption("reversal");
    await page.getByRole("button", { name: "Новый раунд" }).click();
    await page.getByRole("heading", { name: "Рынок с разворотом" }).waitFor();
    await turnText(0).waitFor();
    assert(await page.locator("#outcome").isHidden());
    assert(await page.locator("#benchmarks").isHidden());
    await page.locator("#quantity-options label").nth(1).click();
    await page.getByRole("button", { name: "Купить", exact: true }).click();
    await turnText(1).waitFor();
    assert.equal(await page.locator("#position").textContent(), "Лонг · 2");
    await waitRound(2);

    assert(await page.locator("#benchmarks").isVisible());
    assert.equal(await page.locator("#benchmark-metrics tr").count(), 4);
    const baselineLong = page.getByRole("row", { name: /Лонг · 1 контракт/ });
    assert.match(await baselineLong.textContent(), /\+8,40/);
    const baselineShort = page.getByRole("row", { name: /Шорт · 1 контракт/ });
    assert.match(await baselineShort.textContent(), /−13,60/);
    assert.equal(await page.locator("#profit-condition").textContent(), "Не выполнена");
    assert.equal(await page.locator("#drawdown-condition").textContent(), "Соблюдён");
    assert.match(await page.locator("#gross-pnl").textContent(), /\+22,00/);
    assert.match(await page.locator("#spread-cost").textContent(), /−4,00/);
    assert.match(await page.locator("#debrief-fees").textContent(), /−1,20/);
    assert.match(await page.locator("#drawdown-window").textContent(), /Шаги 3–8/);
    assert(await page.getByRole("button", { name: "Купить", exact: true }).isDisabled());

    await page.getByRole("button", { name: "Показать на графике" }).click();
    assert.equal(await page.locator("#chart-equity").getAttribute("aria-pressed"), "true");
    assert.match(await page.locator("#chart").getAttribute("aria-label"), /^Капитал, рубли/);
    await page.setViewportSize({ width: 390, height: 844 });
    assert(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
    assert.deepEqual(await page.locator(".debrief").evaluate((node) =>
      getComputedStyle(node).gridTemplateColumns.split(" ").length), 1);

    await page.reload();
    await turnText(14).waitFor();
    assert(await page.locator("#outcome").isVisible());
    assert(await page.locator("#benchmarks").isVisible());
    await page.locator("#scenario").selectOption("breakout");
    await page.getByRole("button", { name: "Новый раунд" }).click();
    await page.getByRole("heading", { name: "Ложный пробой" }).waitFor();
    await turnText(0).waitFor();
    assert(await page.locator("#outcome").isHidden());
    assert(await page.locator("#benchmarks").isHidden());
    await page.locator("#scenario").selectOption("variable");
    const seed = page.getByLabel("Код повтора");
    await seed.fill("4294967296");
    await page.getByRole("button", { name: "Новый раунд" }).click();
    assert.match(await page.getByRole("alert").textContent(), /4 294 967 295/);
    await seed.fill("0");
    await page.getByRole("button", { name: "Новый раунд" }).click();
    await page.getByRole("heading", { name: "Переменный рынок" }).waitFor();
    await turnText(0).waitFor();
    assert(await page.locator("#replay-result").isHidden());
    await page.getByRole("button", { name: "Пропустить ход" }).click();
    await turnText(1).waitFor();
    const firstPrice = await page.locator("#price").textContent();
    await waitRound(2);
    assert.equal(await page.locator("#replay-code").textContent(), "0");
    await page.getByRole("button", { name: "Повторить рынок" }).click();
    await turnText(0).waitFor();
    assert(await page.locator("#replay-result").isHidden());
    assert(await page.locator("#comparison").isHidden());
    await page.locator("#quantity-options label").nth(1).click();
    await page.getByRole("button", { name: "Купить", exact: true }).click();
    await turnText(1).waitFor();
    assert.equal(await page.locator("#price").textContent(), firstPrice);
    assert(await page.locator("#comparison").isHidden());
    await waitRound(2);

    const costRow = page.locator("#comparison-metrics").getByRole("row", { name: /Издержки/ });
    assert.match(await costRow.textContent(), /5,20/);
    const costDelta = costRow.getByRole("cell").last();
    assert.match(await costDelta.textContent(), /\+5,20/);
    assert.equal(await costDelta.getAttribute("class"), "negative");
    await page.getByRole("button", { name: "Сравнить на графике" }).click();
    assert(await page.locator("#comparison-legend").isVisible());
    assert.match(await page.locator("#chart").getAttribute("aria-label"), /Две попытки/);
    assert(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
    await page.reload();
    await turnText(14).waitFor();
    assert(await page.locator("#comparison").isVisible());

    assert.equal(await page.locator("#history-count").textContent(), "5");
    const port = new URL(url).port;
    await stopServer(server);
    ({ server, url } = await startServer(port));
    await page.reload();
    await turnText(0).waitFor();
    await page.locator(".history summary").click();
    assert.equal(await page.locator("#history-count").textContent(), "5");
    assert.equal(await page.locator("#history-rows tr").count(), 5);
    assert.match(await page.locator("#history-rows").textContent(), /Ежедневный рынок.*UTC/);

    await page.getByRole("link", { name: "Опционы", exact: true }).click();
    await page.getByRole("heading", { name: "Волатильность и премия" }).waitFor();
    const optionTurn = (turn) => page.getByText(`Шаг ${turn} из 5`, { exact: true });
    await optionTurn(0).waitFor();
    assert(await page.locator("#option-attribution").isHidden());
    const initialPremium = await page.locator("#call-premium").textContent();
    const initialFuture = await page.locator("#future").textContent();
    const initialCost = await page.locator("#straddle-cost").textContent();
    const breakEvens = await page.locator("#straddle-break-evens").textContent();
    assert.match(breakEvens, /95,\d{2}.*104,\d{2}/);
    await page.getByRole("button", { name: "Купить стрэддл" }).click();
    await optionTurn(1).waitFor();
    assert.equal(await page.locator("#position").textContent(), "Стрэддл");
    assert.equal(await page.locator("#straddle-cost").textContent(), initialCost);
    assert.equal(await page.locator("#straddle-break-evens").textContent(), breakEvens);
    assert.equal(await page.locator("#option-trades tr").count(), 2);
    assert.equal(await page.locator("#future").textContent(), initialFuture);
    assert.equal(await page.locator("#volatility").textContent(), "56%");
    assert.notEqual(await page.locator("#call-premium").textContent(), initialPremium);
    assert(await page.locator("#option-attribution").isVisible());
    assert.equal(await page.locator("#option-attribution-rows tr").count(), 2);
    assert.match(await page.locator("#option-quotes").textContent(), /Гамма.*Ро/);
    assert(await page.getByRole("button", { name: "Купить Put" }).isDisabled());
    assert(await page.getByRole("button", { name: "Продать Call" }).isDisabled());
    for (let turn = 2; turn <= 5; turn += 1) {
      await page.getByRole("button", { name: "Пропустить ход" }).click();
      await optionTurn(turn).waitFor();
    }
    assert.match(await page.locator("#outcome-detail").textContent(), /Выплата по стрэддлу 7,00/);
    assert.equal(await page.locator("#option-trades tr").count(), 4);
    assert.equal(await page.locator("#position").textContent(), "Без позиции");
    assert(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
    await page.reload();
    await optionTurn(5).waitFor();
    assert(await page.locator("#option-outcome").isVisible());
    await page.getByRole("button", { name: "Новый раунд", exact: true }).click();
    await optionTurn(0).waitFor();
    await page.getByRole("button", { name: "Продать Call" }).click();
    await optionTurn(1).waitFor();
    assert.equal(await page.locator("#position").textContent(), "Шорт · Call");
    assert.match(await page.locator("#option-collateral").textContent(), /180,00/);
    assert(await page.getByRole("button", { name: "Купить стрэддл" }).isDisabled());
    await page.reload();
    await optionTurn(1).waitFor();
    assert.equal(await page.locator("#position").textContent(), "Шорт · Call");
    await page.getByRole("button", { name: "Закрыть позицию" }).click();
    await optionTurn(2).waitFor();
    assert.equal(await page.locator("#position").textContent(), "Без позиции");
    assert.match(await page.locator("#option-trades").textContent(), /Выкуп шорта/);

    await page.locator("#option-scenario").selectOption("flat");
    await page.getByRole("button", { name: "Новый раунд", exact: true }).click();
    await page.getByRole("heading", { name: "Фьючерс у страйка", exact: true }).waitFor();
    await optionTurn(0).waitFor();
    assert.equal(await page.locator("#straddle-cost").textContent(), initialCost);
    await page.getByRole("button", { name: "Купить стрэддл" }).click();
    await optionTurn(1).waitFor();
    await page.reload();
    await optionTurn(1).waitFor();
    assert.equal(await page.locator("#option-scenario").inputValue(), "flat");
    for (let turn = 2; turn <= 5; turn += 1) {
      await page.getByRole("button", { name: "Пропустить ход" }).click();
      await optionTurn(turn).waitFor();
      assert.equal(await page.locator("#future").textContent(), initialFuture);
    }
    assert.match(await page.locator("#outcome-detail").textContent(), /Выплата по стрэддлу 0,00/);
    assert.equal(await page.locator("#pnl").textContent(), `−${initialCost}`);

    await page.getByRole("link", { name: "Фьючерсы", exact: true }).click();
    await turnText(0).waitFor();
    assert.equal(await page.locator("#history-count").textContent(), "7");
    assert.match(await page.locator("#history-rows").textContent(), /Опционы · Фьючерс у страйка/);

    await page.locator("#scenario").selectOption("margin");
    await page.getByRole("button", { name: "Новый раунд" }).click();
    await page.getByRole("heading", { name: "Маржинальный стресс" }).waitFor();
    await turnText(0).waitFor();
    assert(await page.locator("#risk-panel").isVisible());
    assert.match(await page.locator("#risk-margin").textContent(), /125,00/);
    await page.locator("#quantity-options label").nth(3).click();
    await page.getByRole("button", { name: "Купить", exact: true }).click();
    await turnText(1).waitFor();
    for (let turn = 2; turn <= 4; turn += 1) {
      await page.getByRole("button", { name: "Пропустить ход" }).click();
      await turnText(turn).waitFor();
    }
    assert.equal(await page.locator("#position").textContent(), "Без позиции");
    assert.match(await page.locator("#risk-margin").textContent(), /400,00/);
    assert.match(await page.locator("#risk-liquidation").textContent(), /контрактов: 4/);
    await page.reload();
    await turnText(4).waitFor();
    assert(await page.locator("#risk-liquidation").isVisible());
    assert(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth));

    assert.deepEqual(errors, []);
    console.log("Chrome passed margin stress, short options, both straddle scenarios, saved history and mobile layout.");
  } finally {
    await browser?.close();
    await stopServer(server);
  }
}

smoke().catch((error) => {
  console.error(error);
  process.exitCode = 1;
});
