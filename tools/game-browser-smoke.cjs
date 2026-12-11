"use strict";

const assert = require("node:assert/strict");
const { spawn } = require("node:child_process");
const { once } = require("node:events");
const { createInterface } = require("node:readline");
const { chromium } = require("playwright-core");

async function smoke() {
  const server = spawn("./target/debug/condor-game", ["--port", "0"], {
    stdio: ["ignore", "pipe", "inherit"],
  });
  const stdout = createInterface({ input: server.stdout });
  let browser;
  try {
    const [url] = await once(stdout, "line", { signal: AbortSignal.timeout(5000) });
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

    assert.deepEqual(errors, []);
    console.log("Chrome passed replay comparison, mobile layout and reload.");
  } finally {
    await browser?.close();
    server.kill();
    stdout.close();
  }
}

smoke().catch((error) => {
  console.error(error);
  process.exitCode = 1;
});
