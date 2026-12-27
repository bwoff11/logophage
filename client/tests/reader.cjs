"use strict";

const assert = require("node:assert/strict");
const { spawn } = require("node:child_process");
const { once } = require("node:events");
const fs = require("node:fs");
const net = require("node:net");
const os = require("node:os");
const path = require("node:path");
const { test } = require("node:test");
const { setTimeout: delay } = require("node:timers/promises");
const { chromium } = require("playwright");

const repo = path.resolve(__dirname, "../..");
const exe = process.platform === "win32" ? "logophage.exe" : "logophage";
const build = path.resolve(process.argv[2] || path.join(repo, "target/release", exe));
const example = name => path.join(repo, "format/examples", name + ".nou");
const phrase = "月 + “Rain” & 50% #1?";

function fixtures(dir, multiple) {
  // A real cover and an overflowing contents list expose header movement between tabs.
  const rows = [{type:"edition", nou:"0.1", id:"winter.1", work:"winter", lang:"en",
    title:"The Winter Reading Room", credits:[{role:"author", name:"Ada North"},{role:"editor",name:"J. Fox"}], cover:"plate"}];
  for (let i = 1; i <= 32; ++i) {
    if (i<=29) rows.push({type:"section", id:"s"+i, parent:"winter.1", role:i===3?"contents":"chapter", title:"Chapter "+i});
    rows.push({type:"block", id:"b"+i, parent:"s"+Math.min(i,29), role:i===3?"item":"paragraph",
      text:i === 1 ? "Before. "+phrase+" After." : i === 2 ? "🌗".repeat(2049) : "Snowfall on day "+i+".",
      ...(i===3 ? {marks:[{role:"link",quote:"Snowfall on day 3.",to:"s15"}]} : {}),
      source:{asset:"plate", page:i, label:String(i)}});
  }
  const art = fs.readFileSync(example("fall"), "utf8").trim().split("\n").map(line => JSON.parse(line))
    .filter(row => row.type === "asset" || row.type === "data");
  if (multiple==="long") {
    rows.length=3;
    rows[2].text="Long chapter. ".repeat(1300);
    multiple=false;
  }
  fs.writeFileSync(path.join(dir, "winter.nou"), [...rows, ...art].map(row => JSON.stringify(row)).join("\n") + "\n");
  if (multiple) fs.copyFileSync(example("last-crossing"), path.join(dir, "crossing.nou"));
}

async function session(t, multiple) {
  const temp = fs.realpathSync(os.tmpdir());
  const dir = fs.mkdtempSync(path.join(temp, "logophage-ui-"));
  let app, browser;
  t.after(async () => {
    await browser?.close();
    if (app?.pid && app.exitCode === null && app.signalCode === null) {
      const closed = once(app, "close");
      app.kill();
      await closed;
    }
    assert.equal(fs.realpathSync(dir), dir);
    assert.equal(path.dirname(dir), temp);
    fs.rmSync(dir, {recursive:true, maxRetries:5});
  });
  fs.mkdirSync(path.join(dir, "books"));
  fixtures(path.join(dir, "books"), multiple);
  const copy = path.join(dir, exe);
  fs.copyFileSync(build, copy);
  const socket = net.createServer().listen(0, "127.0.0.1");
  await once(socket, "listening");
  const { port } = socket.address();
  const origin = "http://127.0.0.1:" + port;
  await new Promise(resolve => socket.close(resolve));
  app = spawn(copy, ["--serve", String(port)], {cwd:dir, windowsHide:true, stdio:"ignore"});
  await once(app, "spawn");
  browser = await chromium.launch(process.env.CHROME_PATH
    ? {executablePath:process.env.CHROME_PATH, headless:true} : {channel:"chrome", headless:true});
  const context = await browser.newContext({serviceWorkers:"block", viewport:{width:1280,height:820}});
  const searches = [], errors = [];
  // Intercept before navigation. No POST or external request can reach a real handler.
  await context.route("**/*", route => {
    const req = route.request(), url = new URL(req.url());
    if (url.origin === origin) {
      if (url.pathname === "/search" && req.method() === "POST") {
        searches.push(req.postDataJSON());
        return route.fulfill({json:{}});
      }
      if (req.method() === "GET") {
        if (url.pathname === "/fonts") return route.fulfill({json:["Winter Serif", "Fixture Sans"]});
        if (url.pathname === "/browsers") return route.fulfill({json:[
          {id:"default",label:"System default"},{id:"firefox",label:"Mozilla Firefox"}]});
        if (url.pathname !== "/search") return route.continue();
      }
    }
    errors.push("Blocked " + req.method() + " " + url.origin + url.pathname);
    return route.abort();
  });
  const page = await context.newPage();
  page.setDefaultTimeout(5000);
  page.on("pageerror", error => errors.push(error.message));
  const deadline = Date.now() + 5000;
  while (true) {
    assert.equal(app.exitCode, null, "Reader exited before startup");
    const alive = await fetch(origin + "/alive", {signal:AbortSignal.timeout(500)}).catch(() => null);
    if (alive?.ok) break;
    assert.ok(Date.now() < deadline, "Reader did not start");
    await delay(50);
  }
  await page.goto(origin);
  const $ = selector => page.locator(selector);
  return {page, $, searches, errors};
}

async function selectText(block, text) {
  await block.evaluate((node, text) => {
    const start = node.firstChild.data.indexOf(text);
    const range = document.createRange();
    range.setStart(node.firstChild, start);
    range.setEnd(node.firstChild, start + text.length);
    const selection = getSelection();
    selection.removeAllRanges();
    selection.addRange(range);
  }, text);
}

test("a lone edition opens directly and searches only the selected phrase", async t => {
  const {$, searches, errors} = await session(t, false);
  await $('[data-block="b1"]').waitFor();
  assert.ok(await $("#library").isHidden());
  await selectText($('[data-block="b1"]'), phrase);
  await $("#selection").waitFor();
  assert.deepEqual(searches, []);
  await $("#google").click();
  await $("#selection").waitFor({state:"hidden"});
  assert.deepEqual(searches, [{browser:"default", text:phrase}]);
  await $("#forward").click();
  await selectText($('[data-block="b2"]'), "🌗".repeat(2048));
  await $("#google:enabled").waitFor();
  await selectText($('[data-block="b2"]'), "🌗".repeat(2049));
  await $("#google:disabled").waitFor();
  assert.equal(searches.length, 1);
  assert.deepEqual(errors, []);
});

test("library, stable sidebar, saved position, typeface and search browser", async t => {
  const {page, $, searches, errors} = await session(t, true);
  await $("#library").waitFor();
  assert.equal(await $("#total").innerText(), "2");
  assert.ok(await $("#resume").isHidden());
  await $("#librarySearch").fill("absent");
  assert.ok(await $("#empty").isVisible());
  await $("#librarySearch").fill("north");
  assert.equal(await $(".volume:visible strong").textContent(), "The Winter Reading Room");
  await $(".volume:visible").click();
  await $("#cover").waitFor();
  await $("#cover").evaluate(image => image.decode());
  const geometry = () => page.evaluate(() => ["book", "cover", "bookTitle", "author", "tabs"].map(id => {
    const {x,y,width,height} = document.getElementById(id).getBoundingClientRect();
    return [x,y,width,height];
  }));
  assert.ok(await $("#chapters").evaluate(nav => nav.scrollHeight > nav.clientHeight));
  const header = await geometry();
  await $("#saved").click();
  assert.ok(await $("#bookmarks").isVisible());
  assert.deepEqual(await geometry(), header);
  await $("#contents").click();
  assert.deepEqual(await geometry(), header);

  await $("#typeButton").click();
  await $("#face").click();
  await $("#fontSearch").fill("winter");
  await $('#fontList button[data-family="Winter Serif"]').click();
  await $("#browser").selectOption("firefox");
  await page.keyboard.press("Escape");
  await $("#forward").click();
  await $("#pin").click();
  await $("#back").click();
  await $("#saved").click();
  await $("#bookmarks button").click();
  assert.equal(await $("#where").innerText(), "Page 2");
  await page.reload();
  await $('[data-block="b2"]').waitFor();
  assert.ok(await $("#library").isHidden());
  assert.equal(await $("#pin").getAttribute("aria-pressed"), "true");
  assert.match(await $(".block").evaluate(node => getComputedStyle(node).fontFamily), /Winter Serif/);
  await $("#typeButton").click();
  await $('#browser option[value="firefox"]').waitFor({state:"attached"});
  assert.equal(await $("#browser").inputValue(), "firefox");
  await page.keyboard.press("Escape");
  await $("#back").click();
  await selectText($('[data-block="b1"]'), phrase);
  await $("#google").click();
  await $("#selection").waitFor({state:"hidden"});
  assert.deepEqual(searches, [{browser:"firefox", text:phrase}]);

  await $("#scanButton").click();
  await $("#facsimile").evaluate(image => image.decode());
  await $("#textButton").click();
  await $("#book").click();
  await $('.volume[title="Last Crossing"]').click();
  await $('[data-block="b5"]').waitFor();
  await $("#saved").click();
  assert.equal(await $("#bookmarks button").count(), 0);
  await page.keyboard.press("Control+f");
  await $("#query").fill("boat");
  await $("#results button").click();
  assert.equal(await $("#paper mark").innerText(), "boat");
  assert.equal(searches.length, 1);
  assert.deepEqual(errors, []);
});

test("shelf filters, inspection and linked contents do not lose the reader’s place", async t => {
  const {page, $, errors} = await session(t, true);
  await $("#library").waitFor();
  assert.equal(await $("#librarySearch").evaluate(n=>getComputedStyle(n).textAlign),"left");
  await $("#showFilters").click();
  await $("#filterStatus").selectOption("unread");
  await $("#filterScans").selectOption("yes");
  await page.waitForFunction(()=>document.getElementById("total").textContent==="1");
  await $(".volume:visible").click({button:"right"});
  await $("#menuInspect").click();
  await $("#bookDetails .facts").waitFor();
  assert.match(await $("#inspectDialog").innerText(),/Noumenon 0\.1/);
  assert.match(await $("#bookDetails").innerText(),/J\. Fox/);
  assert.match(await $("#bookDetails").innerText(),/winter\.nou/);
  await page.keyboard.press("Escape");
  assert.ok(await $("#library").isVisible());
  assert.equal(await page.evaluate(()=>localStorage.getItem("nou:book")),null);
  await $("#filterScans").selectOption("no");
  assert.equal(await $(".volume:visible strong").textContent(),"Last Crossing");
  await $("#resetFilters").click();
  await $("#filterAuthor").selectOption("Ada North");
  await $(".volume:visible .binding").click();
  await $("#chapters button").nth(2).click();
  await $(".contents-row").click();
  assert.equal(await $("#where").innerText(),"Page 15");
  await page.keyboard.press("Alt+ArrowLeft");
  assert.equal(await $("#where").innerText(),"Page 3");
  await $(".contents-row").click();
  await $("#returnLink").click();
  assert.equal(await $("#where").innerText(),"Page 3");
  await $("#pin").click();
  await $("#book").click();
  await $("#resetFilters").click();
  await $("#filterStatus").selectOption("bookmarked");
  assert.equal(await $(".volume:visible strong").textContent(),"The Winter Reading Room");
  assert.deepEqual(errors,[]);
});

test("short pages in one section keep their own position and bookmark",async t=>{
  const {page,$,errors}=await session(t,false);
  await $("#chapters button").last().click();
  for(const n of [30,31,32,31,30,29]) {
    await $(n>Number((await $("#where").innerText()).split(" ")[1])?"#forward":"#back").click();
    await page.evaluate(()=>new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(()=>resolve()))));
    assert.equal(await $("#where").innerText(),"Page "+n);
    if(n===31 && await $("#pin").getAttribute("aria-pressed")==="false") await $("#pin").click();
  }
  await $("#saved").click();
  await $("#bookmarks button").click();
  assert.equal(await $("#where").innerText(),"Page 31");
  assert.deepEqual(errors,[]);
});

test("a long single page is finished only when the end has been reached",async t=>{
  const {page,$,errors}=await session(t,"long");
  await $(".block").waitFor();
  await $("#book").click();
  assert.doesNotMatch(await $(".readStatus").textContent(),/Finished|100%/);
  await $(".volume").click();
  await $("#viewport").evaluate(n=>n.scrollTop=n.scrollHeight);
  await page.waitForFunction(()=>document.getElementById("percent").textContent==="100%");
  await $("#book").click();
  assert.equal(await $(".readStatus").textContent(),"Finished");
  assert.deepEqual(errors,[]);
});
