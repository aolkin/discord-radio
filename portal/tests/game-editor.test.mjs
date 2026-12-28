import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';
import { rejectedNames, typeName, typeTimer } from '../src/game-editor-names.js';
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

const board = JSON.parse(readFileSync(new URL('../preview/fixtures/games/letter-board.json', import.meta.url), 'utf8'));

test('a game keeps its scripts, and renames reach them', () => {
    const form = load(board);
    const { name, ...body } = board;
    assert.deepEqual(gameToServer(form), body);
    const [rule] = messageRules(form);
    rule.actions.push({ type: 'script', code: 'add("guessed", "guessed"); "guessed".remove("guessed");' });
    typeName(form, named(form.settings, 'message'), 'the "secret"');
    typeName(form, named(form.vars, 'guessed'), 'tried');
    typeName(form, named(form.named, 'board'), 'shown');
    typeTimer(form, form.triggers[2], 'clue');
    const { code } = named(form.named, 'shown').formula.script;
    assert.ok(code.includes('settings["the \\"secret\\""].chars()') && code.includes('vars["tried"].contains'));
    assert.equal(rule.conditions[1].script, '!vars["tried"].contains(message.text.to_lower())');
    assert.ok(rule.actions[2].code.includes('named["shown"] == settings["the \\"secret\\""]'));
    assert.ok(rule.actions[2].code.includes('start_timer("clue", 30)'));
    assert.equal(rule.actions[3].code, 'add("tried", "guessed"); "guessed".remove("guessed");');
});
