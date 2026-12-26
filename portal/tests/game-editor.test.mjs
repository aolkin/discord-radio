import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';
import {
    actionOptions,
    addOption,
    addValue,
    blankAction,
    blankCondition,
    comparisonOptions,
    gameFromServer,
    gameToServer,
    rejectedNames,
    removeOption,
    removeValue,
    renameOption,
    retypeValue,
    settleAction,
    settleCondition,
    slotFits,
    slotGroups,
    typeOption,
    typeOptions,
    typedInput,
    typedFits,
    typeName,
} from '../src/game-editor-model.js';
import { currentValues, settingsFilledIn, settingsForm } from '../src/game-settings.js';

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
    assert.deepEqual(actions('message'), ['send', 'react', 'set', 'increase', 'reset', 'turn_off']);
    assert.deepEqual(actions('turned_off'), ['send', 'set', 'increase', 'reset', 'turn_off']);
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

test('a settings form keeps current values and fills the rest with defaults', () => {
    const game = {
        settings: [
            { name: 'clue', type: 'text', default: 'a fish' },
            { name: 'wait', type: 'duration', default: 90 },
            { name: 'loud', type: 'yes_no', default: true },
            { name: 'constructor', type: 'number' },
        ],
        vars: [{ name: 'misses', type: 'number', initial: 0 }],
    };
    assert.deepEqual(settingsForm(game).settings, { clue: 'a fish', wait: 90, loud: true, constructor: 0 });
    const form = settingsForm(game, { clue: '', wait: 0, loud: false });
    assert.deepEqual(form.settings, { clue: '', wait: 0, loud: false, constructor: 0 });
    assert.equal(settingsFilledIn(form), true);

    const shown = currentValues({ game, settings: form.settings, vars: { misses: 2 } });
    assert.deepEqual(
        shown.map(({ label, values }) => [label, ...values.map((value) => `${value.label}: ${value.text}`)]),
        [
            ['Settings', 'clue: (empty)', 'wait (seconds): 0', 'loud: no', 'constructor: 0'],
            ['Vars', 'misses: 2'],
        ],
    );
    form.settings.wait = null;
    assert.equal(settingsFilledIn(form), false);
    assert.deepEqual(settingsForm({ name: 'bare' }).settings, {});
});

const hunt = JSON.parse(readFileSync(new URL('../preview/fixtures/games/word-hunt.json', import.meta.url), 'utf8'));

test('a game with every kind of value loads and saves back the same', () => {
    const form = load(hunt);
    assert.equal(named(form.settings, 'solver role').default, null);
    const saved = gameToServer(form);
    assert.deepEqual(saved.settings, hunt.settings);
    assert.deepEqual(saved.vars, hunt.vars);
    form.vars.push({ name: 'emptied', type: 'number', initial: null });
    assert.equal(gameToServer(form).vars.at(-1).initial, null);

    const options = (kind) => typeOptions(kind).flatMap((group) => group.options.map(({ value }) => value));
    assert.ok(options('setting').includes('list:choice') && !options('setting').includes('time'));
    assert.ok(!options('setting').some((option) => option.endsWith('user')));
    assert.ok(options('var').includes('list:time') && !options('var').includes('choice'));
    assert.ok(options('var').includes('user') && options('var').includes('list:user'));
    const item = named(form.settings, 'prize');
    for (const option of options('setting')) {
        retypeValue('setting', item, option);
        assert.equal(typeOption(item.type), option);
        assert.equal(gameToServer(form).settings.find(({ name }) => name === 'prize').default === undefined, item.default === null);
    }
});

test('slots of each type offer the values, comparisons and actions that fit', () => {
    const form = load(hunt);
    const offered = (expected) =>
        slotGroups(form, 'message', expected).flatMap(({ options }) => options.map(({ value }) => value));
    assert.deepEqual(offered('user'), ['var:first solver']);
    assert.deepEqual(offered('time'), ['now', 'var:last find']);
    assert.deepEqual(offered('emoji'), ['setting:hints', 'setting:found reaction', 'message:text']);

    const settled = (left, op, right) => {
        const condition = { left, op, right };
        settleCondition(form, 'message', condition);
        return [condition.op, condition.right];
    };
    assert.deepEqual(settled({ setting: 'words' }, 'equals'), ['contains', { value: '' }]);
    assert.deepEqual(settled({ setting: 'hints' }, 'equals', { value: 'x' }), ['equals', { value: 'none' }]);
    assert.deepEqual(settled({ var: 'last find' }, 'equals', 'now'), ['is_empty', undefined]);
    assert.deepEqual(settled({ var: 'solvers' }, 'is_yes'), ['contains', { var: 'first solver' }]);
    assert.deepEqual(settled({ setting: 'prize' }, 'equals'), ['equals', { value: null }]);

    const action = blankAction(form, 'message', 'add');
    assert.deepEqual(action, { type: 'add', var: 'found', value: { value: '' } });
    const set = { type: 'set', var: 'last find', value: { value: 0 } };
    settleAction(form, 'message', set);
    assert.equal(set.value, 'now');

    assert.ok(!slotFits(form, 'message', { value: null }, 'role'));
    assert.ok(!slotFits(form, 'message', { var: 'last find' }, { list: 'text' }));
});

test('typed values are checked against their type', () => {
    for (const [value, type, fits] of [
        [null, 'emoji', true],
        ['<:static:6>', 'emoji', true],
        [['a, b', ''], { list: 'text' }, true],
        [[1, null], { list: 'number' }, false],
        [['a', null], { list: 'playlist' }, false],
        ['a', { list: 'text' }, false],
        ['b', { choice: ['a'] }, false],
        [0, 'text', false],
    ]) {
        assert.equal(typedFits(value, type), fits);
    }
    assert.equal(typedInput('a', { list: 'text' }), 'text');
});

test('a default follows its option', () => {
    const form = load(hunt);
    const hints = named(form.settings, 'hints');
    renameOption(hints, 0, ' no hints ');
    assert.deepEqual([hints.type.choice, hints.default], [['no hints', 'first letters'], 'no hints']);
    addOption(hints);
    removeOption(hints, 0);
    assert.deepEqual([hints.type.choice, hints.default], [['first letters', 'option 3'], 'first letters']);
    renameOption(hints, 1, 'first letters');
    renameOption(hints, 1, 'option 3');
    assert.equal(hints.default, 'first letters');
});

test('placing needs every guild value, and rows show names', () => {
    const guildChoices = {
        role: [{ value: '4', label: 'Solver' }],
        channel: [{ value: '2', label: '#general' }],
        emoji: [],
    };
    const game = { ...hunt, settings: [...hunt.settings, { name: 'mods', type: { list: 'role' } }] };
    const form = settingsForm(game);
    form.settings.words.push('c');
    assert.equal(hunt.settings[0].default.length, 2);
    assert.equal(settingsFilledIn(form), false);
    Object.assign(form.settings, { 'solver role': '4', 'news channel': '2' });
    assert.equal(settingsFilledIn(form), false);
    form.settings.mods.push('4', '9');
    form.settings['found reaction'] = '<:static:6>';
    assert.equal(settingsFilledIn(form), true);
    assert.equal(settingsForm(hunt, { 'found reaction': null }).settings['found reaction'], null);

    const find = '2026-01-02T03:04:05Z';
    const vars = { found: [], 'last find': find, 'first solver': '6', solvers: ['5', '6'] };
    const shown = currentValues({ game, settings: form.settings, vars }, guildChoices);
    assert.deepEqual(
        shown.flatMap(({ values }) => values.map(({ text }) => text)),
        [
            '"ready, set, go", "lighthouse", "c"',
            'none',
            ':static:',
            '(empty)',
            'Solver',
            '#general',
            'Solver, unknown role',
            '(empty)',
            new Date(find).toLocaleString(),
            '6',
            '5, 6',
        ],
    );
});
