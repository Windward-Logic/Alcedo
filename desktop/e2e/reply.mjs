// Replying in the real app, on mock data (task 3.6): Reply All from the
// button's menu fills To and Cc and quotes the mail, with the keyboard in the
// body; Reply to List is not offered for mail from nobody's list; Ctrl+R
// replies and does not reload the page; Forward starts empty, with the
// keyboard in To, and leaves the original's attachments behind; a message
// being written is asked about before a reply replaces it.
// Run with ALCEDO_MOCK=1 ... run-e2e.sh reply.mjs.
import { openApp, waitUntil } from './webdriver.mjs';

const [application] = process.argv.slice(2);
const CONTROL = '\uE009';
const RELEASE = '\uE000';

const app = await openApp(application);
try {
  const element = (selector) => app.find('css selector', selector);
  const clickOn = async (selector) => app.click(await element(selector));
  const value = (script) => app.run(`return ${script}`);
  const text = (selector) => value(`document.querySelector('${selector}')?.textContent ?? ''`);
  const textIs = (selector, wanted) =>
    waitUntil(`${selector} to read ${wanted}`, async () => (await text(selector)) === wanted);
  const composer = '.composer:not([hidden])';
  const composerShown = (what = 'the composer') => waitUntil(what, () => value(`Boolean(document.querySelector('${composer}'))`));
  const composerGone = () => waitUntil('the composer to close', () => value(`document.querySelector('.composer') === null`));
  const chips = (field) =>
    value(`[...document.querySelectorAll('.recipient-field[data-field="${field}"] .recipient-chip-name')].map((chip) => chip.textContent)`);
  const subject = () =>
    value(`[...document.querySelectorAll('.composer label')]
      .find((row) => row.querySelector('span').textContent === 'Subject').querySelector('input').value`);
  const bodyText = () => value(`document.querySelector('textarea[aria-label="Message body"]')?.value ?? ''`);
  const activeLabel = () => value(`document.activeElement?.getAttribute('aria-label') ?? document.activeElement?.tagName`);
  const toolbarButton = (label) => `//div[@role='toolbar']//button[normalize-space()='${label}']`;
  const menuItems = () => value(`[...document.querySelectorAll('[role=menu] [role=menuitem]')].map((item) => item.textContent)`);
  const check = (what, ok, detail) => {
    if (!ok) throw new Error(`${what}: ${JSON.stringify(detail)}`);
  };
  /** Discard Draft, which asks, and Discard. */
  const discardWritten = async () => {
    await clickOn('.composer [aria-label="Discard Draft"]');
    await textIs('.dialog h2', 'Discard draft?');
    await clickOn('.dialog-buttons .destructive');
    await composerGone();
  };
  const clickRow = async (subjectText) => {
    const index = await waitUntil(
      `the row ${subjectText}`,
      () =>
        value(`[...document.querySelectorAll('.row:not(.placeholder)')]
          .find((row) => row.querySelector('.subject-line')?.textContent.includes('${subjectText}'))
          ?.getAttribute('aria-rowindex') ?? null`),
      30_000,
    );
    // As the other checks do: the list may show only a few rows above the reader.
    await value(`document.querySelector('.row[aria-rowindex="${index}"]').scrollIntoView({ block: 'center' })`);
    await clickOn(`.row[aria-rowindex="${index}"]`);
    await waitUntil(`the reader to show ${subjectText}`, async () => (await text('.reader-subject')).includes(subjectText));
  };

  // Alice's Sent folder holds the demo mails she wrote: one to Jordan, one to
  // Sam Rivera with Priya in Cc.
  const sent = '.account[aria-label="Alice Gmail"] .folder-button.kind-sent';
  await waitUntil('the Sent folder', () => value(`Boolean(document.querySelector('${sent}'))`), 30_000);
  await clickOn(sent);
  // Reply All to a mail the account sent: the others on it are written to.
  await clickRow('Re: Design review feedback');
  await waitUntil('the body to load', () => value(`Boolean(document.querySelector('iframe.mail-frame'))`));
  await waitUntil('Reply to come on', () =>
    value(`[...document.querySelectorAll('[role=toolbar] button')].some((b) => b.textContent === 'Reply' && !b.disabled)`));
  await clickOn('[aria-label="More reply options"]');
  await waitUntil('the Reply menu', async () => (await menuItems()).length > 0);
  const offered = await menuItems();
  check(
    'the Reply menu has Reply All, then the replies in a new window, and not Reply to List (the mail is not from a list)',
    offered.join('|') === 'Reply All|Reply in New Window|Reply All in New Window',
    offered,
  );
  await app.click(await app.find('xpath', "//*[@role='menuitem'][normalize-space()='Reply All']"));
  await composerShown('the reply all');
  check('To', (await chips('to')).join('|') === 'sam@client.org', await chips('to'));
  check('Cc', (await chips('cc')).join('|') === 'priya@company.io', await chips('cc'));
  check('subject', (await subject()) === 'Re: Design review feedback', await subject());
  const quoted = await bodyText();
  check('the mail is quoted', quoted.includes('wrote:') && quoted.includes('> I left a few comments inline on the latest mockups.'), quoted);
  check('the keyboard is in the body', (await activeLabel()) === 'Message body', await activeLabel());

  // Discard asks (a reply has recipients), and Discard closes it.
  await discardWritten();

  // Ctrl+R replies to the open mail, and the page stays (no reload).
  await value(`window.__stayed = 1`);
  await app.type(await element('.list-scroll'), `${CONTROL}r${RELEASE}`);
  await composerShown('the reply from Ctrl+R');
  check('Ctrl+R did not reload the page', (await value(`window.__stayed`)) === 1, await value(`window.__stayed`));
  check('Ctrl+R wrote to the sender', (await chips('to')).join('|') === 'sam@client.org', await chips('to'));
  check('and no Cc', (await chips('cc')).length === 0, await chips('cc'));
  await discardWritten();

  // Forward a mail with an attachment: empty To with the keyboard in it, the
  // header block, and no attachment.
  await clickOn('.account[aria-label="Alice Gmail"] .folder-button.kind-inbox');
  await clickRow('Contract and brief attached');
  await waitUntil('its attachments', () => value(`document.querySelectorAll('.attachments .attachment').length >= 2`));
  await app.click(await app.find('xpath', toolbarButton('Forward')));
  await composerShown('the forward');
  check('Forward has no recipient', (await chips('to')).length === 0, await chips('to'));
  check('Forward subject', (await subject()) === 'Fwd: Contract and brief attached', await subject());
  check('the keyboard is in To', (await activeLabel()) === 'To', await activeLabel());
  const forwarded = await bodyText();
  check('the forward block', forwarded.includes('---------- Forwarded message ---------') && forwarded.includes('Subject: Contract and brief attached'), forwarded);
  check('no attachment is carried', (await value(`document.querySelectorAll('.composer-attachment').length`)) === 0, 'a chip');

  // Replying over a message being written asks first; Keep editing keeps it.
  await clickRow('Spring sale');
  await app.click(await app.find('xpath', toolbarButton('Reply')));
  await textIs('.dialog h2', 'Discard draft?');
  await clickOn('.dialog-buttons button');
  await waitUntil('the question to close', async () => (await text('.dialog')) === '');
  await app.type(await element('.list-scroll'), `${CONTROL}n${RELEASE}`);
  await composerShown('the forward to come back with Ctrl+N');
  check('the forward is still there', (await subject()) === 'Fwd: Contract and brief attached', await subject());
  await clickRow('Spring sale');
  await app.click(await app.find('xpath', toolbarButton('Reply')));
  await textIs('.dialog h2', 'Discard draft?');
  await clickOn('.dialog-buttons .destructive');
  await composerShown('the reply after Discard');
  await waitUntil('the reply', async () => (await subject()) === 'Re: Spring sale: 40% off everything');

  // An HTML mail is quoted in the shared editor, made safe: its words are
  // there, its remote picture is not, and the keyboard is in the editor.
  const editorHtml = async () => {
    await app.frame(await element('iframe.editor-frame'));
    try {
      return await value(`document.getElementById('editor')?.innerHTML ?? ''`);
    } finally {
      await app.topFrame();
    }
  };
  const quotedHtml = await waitUntil('the quote in the editor', async () => {
    try {
      const html = await editorHtml();
      return html.includes('blockquote') ? html : null;
    } catch {
      return null;
    }
  });
  check('the HTML mail is quoted', quotedHtml.includes('Take 40% off everything this week.'), quotedHtml);
  check('no remote picture reaches the editor', !/<img[^>]+src="https?:/i.test(quotedHtml), quotedHtml);
  check('the keyboard is in the editor frame', (await activeLabel()) === 'IFRAME', await activeLabel());

  console.log(JSON.stringify({ result: 'PASSED' }));
} finally {
  await app.close();
}
