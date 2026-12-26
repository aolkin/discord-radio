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
    gameToServer,
    rejectedNames,
    removeValue,
    retypeValue,
    settleAction,
    settleCondition,
    slotFits,
    slotGroups,
    typedFits,
    typeName,
} from '../src/game-editor-model.js';

const lock = JSON.parse(readFileSync(new URL('../../examples/games/passphrase-lock.json', import.meta.url), 'utf8'));
const load = (game = lock) => gameFromServer('test', structuredClone(game));
const named = (list, name) => list.find((item) => item.name === name);
const messageRules = (form) => form.triggers.find((trigger) => trigger.on === 'message').rules;

test('a saved game saves back the same', () => {
    const { name, ...body } = lock;
    const saved = gameToServer(load());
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
    const offered = (on, expected) =>
        slotGroups(form, on, expected).map(({ label, options }) => [label, ...options.map((o) => o.value)]);
    assert.deepEqual(offered('message', 'text'), [
        ['Settings', 'setting:clue', 'setting:answer', 'setting:reveal'],
        ['Message', 'message:text'],
    ]);
    assert.deepEqual(offered('turned_on', 'duration'), [['Vars', 'var:misses']]);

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

test('a slot whose value was removed or retyped no longer fits', () => {
    const form = load();
    removeValue(form, 'setting', named(form.settings, 'answer'));
    retypeValue('var', named(form.vars, 'misses'), 'text');
    assert.equal(form.vars[0].initial, '');
    assert.ok(!slotFits(form, 'message', { setting: 'answer' }, null));
    assert.ok(!slotFits(form, 'message', { var: 'misses' }, 'number'));
    assert.ok(!slotFits(form, 'turned_on', { message: 'text' }, 'text'));
    assert.ok(slotFits(form, 'message', { message: 'text' }, 'text'));
    assert.ok(!typedFits(null, 'number'));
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
