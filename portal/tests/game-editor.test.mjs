import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';
import {
    actionOptions,
    addValue,
    blankAction,
    blankCondition,
    comparisonOptions,
    gameFromServer,
    gameProblems,
    gameToServer,
    removeValue,
    retypeValue,
    settleAction,
    settleCondition,
    slotGroups,
    typedProblem,
    typeName,
} from '../src/game-editor-model.js';
import { gameReview } from '../src/game-editor-review.js';

const lock = JSON.parse(readFileSync(new URL('../../examples/games/passphrase-lock.json', import.meta.url), 'utf8'));
const load = (game = lock) => gameFromServer('test', structuredClone(game));
const named = (list, name) => list.find((item) => item.name === name);
const messageRules = (form) => form.triggers.find((trigger) => trigger.on === 'message').rules;
const summary = (groups) =>
    groups.map(({ title, status, rows }) => [
        title,
        status,
        ...rows.map(({ label, was, now }) => [label, was, now].filter((part) => part !== null).join(' | ')),
    ]);

test('a saved game loads without problems and saves back the same', () => {
    const { name, ...body } = lock;
    const form = load();
    assert.deepEqual(gameProblems(form), []);
    const saved = gameToServer(form);
    assert.deepEqual(gameToServer(gameFromServer(name, saved)), saved);
    assert.deepEqual(saved.settings, body.settings);
    assert.deepEqual(saved.triggers[1].rules[1], {
        join: 'all',
        conditions: [{ not: false, ...body.triggers[1].rules[1].conditions[0] }],
        actions: body.triggers[1].rules[1].actions,
    });
});

test('pickers offer only what fits', () => {
    const form = load();
    const offered = (on, expected, current) =>
        slotGroups(form, on, expected, current).map(({ label, options }) => [label, ...options.map((o) => o.value)]);
    assert.deepEqual(offered('message', 'text'), [
        ['Settings', 'setting:clue', 'setting:answer', 'setting:reveal'],
        ['Message', 'message:text'],
    ]);
    assert.deepEqual(offered('turned_on', 'duration'), [['Vars', 'var:misses']]);
    assert.deepEqual(offered('message', 'number', { setting: 'clue' })[0], ['Pick another value', 'setting:clue']);

    const comparing = (left, op) => comparisonOptions(form, { left, op }).map(({ value }) => value);
    assert.deepEqual(comparing({ message: 'text' }, 'equals'), ['equals', 'contains', 'is_one_letter', 'is_empty']);
    assert.deepEqual(comparing({ var: 'misses' }, 'equals'), ['equals', 'more_than', 'less_than']);

    const actions = (on) => actionOptions(form, on, 'send').map(({ value }) => value);
    assert.deepEqual(actions('message'), ['send', 'react', 'set', 'increase', 'turn_off']);
    assert.deepEqual(actions('turned_off'), ['send', 'set', 'increase', 'turn_off']);
    form.vars = [];
    assert.deepEqual(actions('turned_off'), ['send', 'turn_off']);
});

test('a rename reaches every slot and brace, and a name that is not allowed waits', () => {
    const form = load();
    const answer = named(form.settings, 'answer');
    const misses = named(form.vars, 'misses');

    typeName(form, misses, 'answer');
    assert.equal(misses.name, 'misses');
    assert.deepEqual(gameProblems(form), ["var 'answer': the name is used twice"]);

    typeName(form, answer, ' $& word ');
    assert.deepEqual(gameProblems(form), []);
    assert.equal(misses.name, 'answer');
    assert.deepEqual(gameToServer(form).settings[1], { name: '$& word', type: 'text', default: 'swordfish' });
    const [, solved, wrong] = messageRules(form);
    assert.deepEqual(solved.conditions[0].right, { setting: '$& word' });
    assert.equal(solved.actions[1].text, '{reveal} Wrong tries: {answer}.');
    assert.equal(wrong.actions[1].var, 'answer');
    assert.equal(form.triggers[0].rules[0].actions[0].var, 'answer');
});

test('removing or retyping a used value leaves problems that name the place', () => {
    const form = load();
    removeValue(form, 'setting', named(form.settings, 'answer'));
    retypeValue('var', named(form.vars, 'misses'), 'text');
    assert.equal(form.vars[0].initial, '');
    assert.equal(typedProblem(null, 'number'), 'a number is missing');
    assert.deepEqual(gameProblems(form), [
        'turned on, rule 1: 0 is a number, not text',
        "player's message, rule 2: there is no setting 'answer'",
        "player's message, rule 3: 'misses' is text, not a number",
    ]);
    removeValue(form, 'var', form.vars[0]);
    assert.ok(gameProblems(form).includes("player's message, rule 2: there is no game value 'misses'"));
});

test('changing a left slot or a var resets only what no longer fits', () => {
    const form = load();
    addValue(form, 'var');
    addValue(form, 'var');
    retypeValue('var', named(form.vars, 'new var 2'), 'yes_no');
    const after = (condition) => {
        settleCondition(form, 'message', condition);
        return condition;
    };
    assert.deepEqual(after({ left: { setting: 'clue' }, op: 'contains', right: { value: 'x' } }), {
        left: { setting: 'clue' },
        op: 'contains',
        right: { value: 'x' },
    });
    assert.deepEqual(after({ left: { var: 'misses' }, op: 'contains', right: { value: 'x' } }), {
        left: { var: 'misses' },
        op: 'equals',
        right: { value: 0 },
    });
    assert.deepEqual(after({ left: { var: 'new var 2' }, op: 'equals', right: { value: 'x' } }).right, {
        value: false,
    });
    assert.deepEqual(after({ left: { var: 'new var 2' }, op: 'more_than', right: { value: 1 } }), {
        left: { var: 'new var 2' },
        op: 'is_yes',
    });

    const action = blankAction(form, 'message', 'set');
    assert.deepEqual(action, { type: 'set', var: 'misses', value: { value: 0 } });
    action.value = { value: 4 };
    action.var = 'new var';
    settleAction(form, 'message', action);
    assert.deepEqual(action.value, { value: 4 });
    action.var = 'new var 2';
    settleAction(form, 'message', action);
    assert.deepEqual(action.value, { value: false });
    assert.equal(blankCondition(load({ settings: [], vars: [] }), 'turned_on'), null);
});

test('the review reads as sentences per setting, var and rule', () => {
    const saved = load();
    const form = structuredClone(saved);
    typeName(form, named(form.settings, 'answer'), 'secret');
    named(form.settings, 'secret').default = '';
    assert.deepEqual(summary(gameReview(saved, form)), [
        ['Setting: secret', 'changed', 'Name | answer | secret', 'Default | "swordfish" | (empty)'],
    ]);

    const rules = messageRules(form);
    rules.push(...rules.splice(0, 1));
    rules[0].conditions.push({ not: true, left: { var: 'misses' }, op: 'more_than', right: { value: 3 } });
    rules[1].actions = [];
    form.triggers.shift();
    form.triggers.push({ on: 'turned_off', rules: [] });
    assert.deepEqual(summary(gameReview(saved, form)).slice(1), [
        [
            "Player's message, rule 1",
            'changed',
            'Position | rule 2 | rule 1',
            'If | message text equals secret | message text equals secret and not (misses is more than 3)',
        ],
        [
            "Player's message, rule 2",
            'changed',
            'Position | rule 3 | rule 2',
            'Then | react with ❌, then increase misses by 1 | nothing (ignore it)',
        ],
        ["Player's message, rule 3", 'changed', 'Position | rule 1 | rule 3'],
        ['Trigger: turned on', 'removed'],
        ['Turned on, rule 1', 'removed', 'If | always', 'Then | set misses to 0, then send "{clue}"'],
        ['Trigger: turned off', 'added'],
    ]);
});

test('the review follows two values that swap names', () => {
    const saved = load();
    const form = structuredClone(saved);
    const [clue, answer] = form.settings;
    typeName(form, clue, 'other');
    typeName(form, answer, 'clue');
    typeName(form, clue, 'answer');
    assert.deepEqual(summary(gameReview(saved, form)), [
        ['Setting: answer', 'changed', 'Name | clue | answer'],
        ['Setting: clue', 'changed', 'Name | answer | clue'],
    ]);
});
