import assert from 'node:assert/strict';
import { after, before, test } from 'node:test';
import { host, launch, open } from './helpers.mjs';

let browser, server, page, errors;

before(async () => {
  server = await host('tests/app');
  browser = await launch();
  ({ page, errors } = await open(browser, server.url));
});
after(async () => {
  await browser?.close();
  server?.close();
});

const text = (id) => page.locator(`#${id}`).evaluate((e) => e.textContent);
const value = (id) => page.locator(`#${id}`).evaluate((e) => e.value);

/** The DOM matches, and nothing was reported along the way. */
async function clean() {
  assert.deepEqual(await page.evaluate(() => window.app.verify()), []);
  assert.deepEqual(await page.evaluate(() => window.mismatches), []);
  assert.deepEqual(errors, []);
}

test('controlled inputs show the state, not the edit', async () => {
  await page.focus('#digits');
  await page.locator('#digits').evaluate((e) => e.setSelectionRange(1, 1));
  await page.keyboard.type('2x3');
  assert.equal(await value('digits'), '123');
  assert.equal(await text('digits-out'), '123');
  await page.click('#set-digits');
  assert.equal(await value('digits'), '42');

  await page.click('#locked');
  assert.equal(await page.isChecked('#locked'), true);

  assert.equal(await value('choice'), 'b');
  await page.selectOption('#choice', 'c');
  assert.equal(await text('choice-out'), 'c');

  await page.fill('#text', 'päivää\n🎉');
  assert.equal(await text('text-out'), 'päivää\n🎉');

  await page.fill('#committed', 'abc');
  await page.locator('#committed').blur();
  assert.equal(await value('committed'), 'ABC');
  await clean();
});

test('the caret stays put while typing in the middle', async () => {
  await page.click('#set-digits');
  await page.focus('#digits');
  await page.locator('#digits').evaluate((e) => e.setSelectionRange(0, 0));
  await page.keyboard.type('19');
  assert.equal(await value('digits'), '1942');
  assert.equal(await page.locator('#digits').evaluate((e) => e.selectionStart), 2);
  await clean();
});

test('focus, and blur caused by removal', async () => {
  await page.click('#open');
  assert.equal(await page.evaluate(() => document.activeElement.id), 'field');
  assert.equal(await page.locator('#field').evaluate((e) => e.selectionEnd - e.selectionStart), 9);
  assert.equal(await text('focus-out'), '1/0');
  await page.keyboard.press('Escape');
  assert.equal(await page.locator('#field').count(), 0);
  // Its handlers went away together with the element.
  assert.equal(await text('focus-out'), '1/0');
  await clean();
});

test('strings survive the trip', async () => {
  const expected = [
    '\uFEFFstarts with a BOM',
    'é ü 漢字 🎉 \u{1F468}\u200D\u{1F469}\u200D\u{1F467} 𝄞',
    '<b>&amp; "quotes" \'n\' \0 nul \r\n\ttab\u00A0',
    '',
  ];
  for (let round = 0; round < 2; round++) {
    for (const [i, want] of expected.entries()) {
      assert.equal(await text('string'), want);
      assert.equal(await page.getAttribute('#string', 'title'), want);
      assert.equal((await text('long')).length, i * 20_000 * 4);
      assert.equal(await text('after-string'), 'after');
      await page.click('#next-string');
    }
  }
  await clean();
});

test('fragments move as a unit', async () => {
  const list = () => page.locator('#list').evaluate((e) => e.innerText.replaceAll(/\s+/g, ' ').trim());
  const show = (items) => items.map((i) => (i % 2 ? `${i}` : `${i} even`)).join(' ');
  assert.equal(await list(), show([0, 1, 2, 3, 4, 5]));
  await page.click('#reverse');
  assert.equal(await list(), show([5, 4, 3, 2, 1, 0]));
  await page.click('#rotate');
  assert.equal(await list(), show([3, 2, 1, 0, 5, 4]));
  await page.click('#shrink');
  assert.equal(await list(), show([3, 2]));
  await page.click('#grow');
  assert.equal(await list(), show([0, 1, 2, 3, 4, 5, 6, 7, 8]));
  await clean();
});

test('events', async () => {
  await page.click('#link');
  assert.equal(new URL(page.url()).hash, '', 'default prevented');
  await page.click('#stop');
  await page.focus('#keys');
  await page.keyboard.press('a');
  await page.keyboard.press('Control+b');
  assert.equal(await text('log'), 'enter link section stop a ctrl+Control ctrl+b ');
  await clean();
});

test('timers stop with their component', async () => {
  await page.click('#start-timer');
  await page.waitForFunction(() => Number(document.querySelector('#ticks').textContent) > 3);
  await page.waitForFunction(() => document.querySelector('#late').textContent === 'yes');
  await page.click('#stop-timer');
  const ticks = await text('ticks');
  await page.waitForTimeout(50);
  assert.equal(await text('ticks'), ticks);
  await clean();
});

test('classes and styles', async () => {
  for (let i = 0; i < 4; i++) {
    await page.click('#style');
    const odd = (await page.getAttribute('#styled', 'class')).includes('odd') ? 'odd' : '';
    for (const id of ['one-class', 'one-class-svg']) assert.equal((await page.getAttribute(`#${id}`, 'class')) ?? '', odd);
    await clean();
  }
  assert.equal(await page.getAttribute('#styled', 'class'), 'one two odd');
});

test('every HTML element', async () => {
  for (let i = 0; i < 3; i++) await page.click('#bump');
  const found = await page.evaluate(() => {
    const section = document.querySelector('#elements');
    const elements = [...section.querySelectorAll('[data-tag]')];
    return {
      count: Number(section.dataset.count),
      wrong: elements.filter((e) => e.localName !== e.dataset.tag || e.getAttribute('title') !== '3').map((e) => e.dataset.tag),
      unknown: elements.filter((e) => e instanceof HTMLUnknownElement).map((e) => e.localName),
      total: elements.length,
      circle: section.querySelector('circle') instanceof SVGCircleElement,
      paragraph: section.querySelector('foreignObject p') instanceof HTMLParagraphElement,
    };
  });
  assert.equal(found.total, found.count + 1);
  assert.deepEqual(found.wrong, []);
  assert.ok(found.circle && found.paragraph);
  // Only elements that browsers themselves have dropped.
  const dropped = ['applet', 'basefont', 'bgsound', 'blink', 'image', 'keygen', 'menuitem', 'multicol', 'nobr', 'rb', 'rtc', 'spacer', 'search', 'noembed', 'noframes', 'plaintext', 'tt', 'acronym', 'big', 'center', 'strike', 'slot'];
  assert.deepEqual(found.unknown.filter((t) => !dropped.includes(t)), []);
  await clean();
});

test('the verifier notices interference', async () => {
  const provoke = async (change) => {
    await page.evaluate(() => { window.mismatches.length = 0; });
    await page.evaluate(change);
    const direct = await page.evaluate(() => window.app.verify());
    const reported = await page.evaluate(() => window.mismatches);
    return { direct, reported };
  };
  const extra = await provoke(() => document.querySelector('#list').append('x'));
  assert.equal(extra.direct[0].what, 'unexpected node');
  assert.equal(extra.reported[0].when, 'outside interference');
  await page.evaluate(() => document.querySelector('#list').lastChild.remove());

  const attr = await provoke(() => document.querySelector('#string').setAttribute('lang', 'fi'));
  assert.equal(attr.direct[0].what, 'attribute lang');
  await page.evaluate(() => document.querySelector('#string').removeAttribute('lang'));

  // Properties do not trigger mutation observers; the comparison finds them.
  const prop = await provoke(() => { document.querySelector('#digits').value = 'nope'; });
  assert.equal(prop.direct[0].what, 'property value');
  assert.equal(prop.direct[0].actual, 'nope');
});
