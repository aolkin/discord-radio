import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';
import { rejectedNames, typeName } from '../src/game-editor-names.js';
import { gameFromServer, gameToServer } from '../src/game-editor-rules.js';

const lock = JSON.parse(readFileSync(new URL('../../examples/games/passphrase-lock.json', import.meta.url), 'utf8'));
const load = (game = lock) => gameFromServer('test', structuredClone(game));
const named = (list, name) => list.find((item) => item.name === name);
const messageRules = (form) => form.triggers.find((trigger) => trigger.on === 'message').rules;

test('a saved game saves back the same', () => {
    const { name, ...body } = lock;
    assert.deepEqual(gameToServer(load()), body);
});

test('a rename reaches every slot and brace, and a name that is not allowed waits', () => {
    const form = load();
    const answer = named(form.settings, 'answer');
    const misses = named(form.vars, 'misses');

    typeName(form, misses, 'answer');
    assert.equal(misses.name, 'misses');
    assert.deepEqual(rejectedNames(form), [misses]);
    for (const name of ['', 'a {b}', 'message text']) {
        typeName(form, answer, name);
        assert.equal(answer.rejectedName, name);
    }

    typeName(form, answer, ' $& word ');
    assert.deepEqual(rejectedNames(form), []);
    assert.equal(misses.name, 'answer');
    assert.deepEqual(gameToServer(form).settings[1], { name: '$& word', type: 'text', default: 'swordfish' });
    const [, solved, wrong] = messageRules(form);
    assert.deepEqual(solved.conditions[0].right, { setting: '$& word' });
    assert.equal(solved.actions[1].text, '{reveal} Wrong tries: {answer}.');
    assert.equal(wrong.actions[1].var, 'answer');
    assert.equal(form.triggers[0].rules[0].actions[0].var, 'answer');
});
