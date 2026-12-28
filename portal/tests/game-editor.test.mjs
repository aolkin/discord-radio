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
    assert.deepEqual(comparing({ message: 'text' }, 'equals'), ['equals', 'matches', 'is_one_of', 'contains', 'is_one_letter', 'is_empty']);
    assert.deepEqual(comparing({ var: 'misses' }, 'equals'), ['equals', 'more_than', 'less_than']);

    const actions = (on) => actionOptions(form, on, 'send').map(({ value }) => value);
    assert.deepEqual(actions('message'), [
        'send',
        'react',
        'unreact',
        'countdown',
        'set',
        'increase',
        'reset',
        'command',
        'give_role',
        'remove_role',
        'start_timer',
        'cancel_timer',
        'turn_off',
        'if',
    ]);
    assert.deepEqual(actions('turned_off'), ['send', 'set', 'increase', 'reset', 'command', 'give_role', 'remove_role', 'start_timer', 'cancel_timer', 'turn_off', 'if']);
    form.vars = [];
    assert.deepEqual(actions('turned_off'), ['send', 'command', 'give_role', 'remove_role', 'start_timer', 'cancel_timer', 'turn_off', 'if']);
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

    const shown = currentValues({ game, settings: form.settings, vars: { misses: 2 } }, {});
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
    assert.deepEqual(offered('user'), ['var:first solver', 'message:author']);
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
    assert.deepEqual(settled({ message: 'text' }, 'matches', { value: 'x' }), ['matches', { value: 'x' }]);
    assert.deepEqual(settled({ message: 'text' }, 'is_one_of', { value: 'x' }), ['is_one_of', { value: ['x'] }]);
    assert.deepEqual(settled({ message: 'author' }, 'is_one_of'), ['is_one_of', { var: 'solvers' }]);
    assert.deepEqual(settled({ var: 'found' }, 'contains_all_of', { setting: 'words' }), ['contains_all_of', { setting: 'words' }]);

    const action = blankAction(form, 'message', 'add');
    assert.deepEqual(action, { type: 'add', var: 'found', value: { value: '' } });
    const giveRole = (on) => blankAction(form, on, 'give_role');
    assert.deepEqual(giveRole('message'), { type: 'give_role', role: { setting: 'solver role' }, user: { message: 'author' } });
    assert.deepEqual(giveRole('turned_on').user, { var: 'first solver' });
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
    const firstOf = (list) => ({ formula: { op: 'item', args: [{ value: 1 }, { var: list }] } });
    const leader = { name: 'leader', formula: firstOf('solvers') };
    const state = { game: { ...game, named: [leader] }, settings: form.settings, vars };
    const shown = currentValues(state, { leader: { value: '5' } }, guildChoices);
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
            '5',
        ],
    );
});

const combination = JSON.parse(
    readFileSync(new URL('../preview/fixtures/games/combination-lock.json', import.meta.url), 'utf8'),
);
const formula = (op, ...args) => ({ formula: { op, args } });

test('a game with formulas loads, renames and saves back', () => {
    const form = load(combination);
    assert.deepEqual(gameToServer(form).named, combination.named);

    typeName(form, named(form.named, 'wait'), 'time left');
    typeName(form, named(form.vars, 'progress'), 'step');
    typeName(form, named(form.named, 'guess'), 'said');
    assert.deepEqual(rejectedNames(form), []);
    const [waiting, trying] = messageRules(form);
    assert.deepEqual(waiting.conditions[0].left, { named: 'time left' });
    assert.equal(waiting.actions[0].text, 'Wait {time left} seconds.');
    assert.deepEqual(named(form.named, 'is right').formula, formula('equals', { named: 'said' }, { named: 'next step' }));
    assert.deepEqual(trying.actions[2].value.formula.args[1], formula('plus', { var: 'step' }, { value: 1 }));
});

test('formula slots offer what fits', () => {
    const form = load(combination);
    const offered = (on, expected, inside) =>
        slotGroups(form, on, expected, inside).flatMap(({ options }) => options.map(({ value }) => value));
    assert.deepEqual(offered('message', { list_of: null }), ['setting:steps', 'message:mentions']);
    assert.deepEqual(offered('message', { list_of: 'number' }), []);
    assert.deepEqual(offered('message', 'yes_no'), ['named:is right', 'message:replies_to_bot']);
    assert.deepEqual(offered('message', 'yes_no', named(form.named, 'guess')), ['message:replies_to_bot']);
    assert.deepEqual(offered('turned_on', 'text'), ['setting:right reaction', 'named:next step']);

    const operationsFor = (expected) => operationOptions(expected).map(({ value }) => value);
    assert.deepEqual(operationsFor('emoji'), ['lower', 'item', 'if']);
    assert.deepEqual(operationsFor('role'), ['item', 'if']);
    assert.deepEqual(operationsFor({ list_of: null }), ['if']);

    assert.deepEqual(firstFormula(form, 'message', 'yes_no'), formula('equals', { value: '' }, { value: '' }));
    assert.deepEqual(firstFormula(form, 'message', 'number'), formula('count', { setting: 'steps' }));
    assert.deepEqual(firstFormula(load({}), 'turned_on', 'number'), formula('plus', { value: 0 }, { value: 0 }));
    const { formula: sum } = formula('plus', { var: 'progress' }, { value: 1 });
    assert.deepEqual(blankFormula(form, 'message', 'number', 'minus', sum.args), { op: 'minus', args: sum.args });

    const { args } = blankFormula(form, 'message', 'number', 'seconds_since');
    assert.deepEqual(args, [{ var: 'last try' }]);

    const { formula: same } = formula('equals', { var: 'progress' }, { value: 'x' });
    settleFormula(form, 'message', same, 'yes_no');
    assert.deepEqual(same.args[1], { value: 0 });
    assert.deepEqual(slotFromKey('value:number', null), { value: 0 });

    const listArgs = [{ setting: 'steps' }, { value: [] }];
    const { args: branches } = blankFormula(form, 'message', null, 'if', listArgs);
    assert.deepEqual(branches[1], { value: '' });
});

test('saving a named value moves the formula, and one that no rule reads is listed', () => {
    const form = load(combination);
    const unused = () => unusedNamed(form).map(({ name }) => name);
    const [waiting, trying] = messageRules(form);
    const reaction = trying.actions[1];
    const original = reaction.emoji;
    assert.equal(canBeNamed(form, original, 'emoji'), true);
    assert.equal(canBeNamed(form, formula('if', { value: true }, { value: 'a' }, { value: 'b' }), 'playlist'), false);
    saveAsNamed(form, reaction, 'emoji', 'mark');
    assert.deepEqual(reaction.emoji, { named: 'mark' });
    assert.deepEqual(named(form.named, 'mark').formula, original);
    assert.deepEqual(unused(), []);

    waiting.conditions = [];
    assert.deepEqual(unused(), []);
    waiting.actions = [
        { type: 'command', command: 'tts_message', fields: { message: { value: 'wait { wait }' }, encoding: { value: '{mark}' } } },
    ];
    assert.deepEqual(unused(), []);
    waiting.actions = [];
    assert.deepEqual(unused(), ['wait']);
    messageRules(form).pop();
    assert.deepEqual(unused(), form.named.map(({ name }) => name));
});

test('a slot reads through formulas and named values to tell whether it fits', () => {
    const form = load(combination);
    assert.ok(slotFits(form, 'message', { named: 'is right' }, 'yes_no'));
    assert.ok(!slotFits(form, 'turned_on', { named: 'is right' }, 'yes_no'));
    assert.ok(!slotFits(form, 'message', formula('lower', { value: 'x' }), 'number'));
    assert.ok(!slotFits(form, 'message', { named: 'gone' }, null));
    named(form.named, 'next step').formula = formula('if', { value: true }, { named: 'next step' }, { value: 1 });
    assert.ok(!slotFits(form, 'message', { named: 'next step' }, 'text'));
});

test('named values show their results, and numbers are rounded', () => {
    const settings = { steps: [], cooldown: 10, 'right reaction': '✅' };
    const state = { game: combination, settings, vars: { progress: 0.1 + 0.2, 'last try': null } };
    const needs = "'message text' needs a player's message";
    const named = { guess: { problem: needs }, wait: { value: -4.21749 }, 'next step': { value: 'red' }, 'is right': { value: true } };
    const [, vars, shown] = currentValues(state, named);
    assert.equal(vars.values[0].text, '0.3');
    assert.deepEqual(
        shown.values.map(({ label, text }) => `${label}: ${text}`),
        [`guess: ${needs}`, 'wait: -4.217', 'next step: "red"', 'is right: yes'],
    );
});

test('games and schedules agree on the fields of each bot command', () => {
    const forSchedules = Object.entries(commandTypes).map(([command, { fields }]) => [
        command,
        fields.map(({ key, optional = false, step, options }) => ({
            name: key,
            required: !optional,
            whole: step === 1,
            options: Array.isArray(options) ? options : undefined,
        })),
    ]);
    const forGames = Object.entries(gameCommands).map(([command, fields]) => [
        command,
        fields.map(({ name, required, whole = false, type }) => ({ name, required, whole, options: type.choice })),
    ]);
    assert.deepEqual(Object.fromEntries(forGames), Object.fromEntries(forSchedules));
});

const escape = JSON.parse(readFileSync(new URL('../preview/fixtures/games/escape-room.json', import.meta.url), 'utf8'));

test('waits, bot commands and ifs load, rename and save back', () => {
    const form = load(escape);
    const actions = (game) => game.triggers.map(({ rules }) => rules.map((rule) => rule.actions));
    const { triggers } = gameToServer(form);
    assert.deepEqual(gameToServer(gameFromServer('test', { ...escape, triggers })).triggers, triggers);
    assert.equal(actions({ triggers })[0][2][3].actions[1].actions[0].reply, false);

    typeName(form, named(form.settings, 'prize'), 'reward');
    typeName(form, named(form.vars, 'tries'), 'wrong tries');
    const [, , solved, missed] = messageRules(form);
    assert.deepEqual(solved.actions[3].condition.left, { setting: 'reward' });
    assert.deepEqual(solved.actions[3].actions[0].fields, { playlist: { setting: 'reward' } });
    assert.equal(solved.actions[3].actions[1].condition.left.var, 'wrong tries');
    assert.deepEqual(missed.actions[2].fields.message, { value: 'Wrong! That was try {wrong tries}.' });
});

test('new actions start filled in, and an if holds one more', () => {
    const form = load(escape);
    const blank = (type, start) => blankAction(form, 'message', type, start);
    const command = (name) => blank('command', { command: name, fields: {} });
    assert.deepEqual(blank('command'), { type: 'command', command: 'advance', fields: {} });
    assert.deepEqual(command('set_signal_preset').fields, { tier: { value: 'manual' } });
    assert.deepEqual(command('send_message').fields, { channel_id: { setting: 'hint channel' }, content: { value: '' } });
    assert.deepEqual(command('turn_game').fields, {
        channel_id: { setting: 'hint channel' },
        title: { value: '' },
        state: { value: 'on' },
    });
    const offered = (ifs) => actionOptions(form, 'message', 'send', ifs).map(({ value }) => value);
    assert.deepEqual([offered(1).includes('if'), offered(2).includes('if')], [true, false]);
    assert.equal(actionOptions(load({}), 'turned_on', 'send').some(({ value }) => value === 'if'), false);
});

const timed = JSON.parse(readFileSync(new URL('../../examples/games/timed-hints.json', import.meta.url), 'utf8'));
const timerTriggers = (form) => form.triggers.filter(({ on }) => on === 'timer');

test('renaming a timer in its trigger reaches every action that uses it', () => {
    const form = load(timed);
    assert.deepEqual(
        gameToServer(form).triggers.map(({ on, timer }) => [on, timer]),
        timed.triggers.map(({ on, timer }) => [on, timer]),
    );
    const [hint, limit] = timerTriggers(form);
    const yes = { left: { value: true }, op: 'is_yes', not: false };
    hint.rules[0].actions.push({ type: 'if', condition: yes, actions: [{ type: 'cancel_timer', timer: 'time limit' }] });

    typeTimer(form, limit, ' next hint ');
    assert.deepEqual([rejectedNames(form), limit.timer], [[limit], 'time limit']);
    assert.deepEqual(timerNames(form), ['next hint', 'time limit']);
    typeTimer(form, hint, 'clue');
    assert.deepEqual([rejectedNames(form), timerNames(form)], [[], ['clue', 'next hint']]);
    assert.equal(hint.rules[0].actions.at(-1).actions[0].timer, 'next hint');
    assert.deepEqual(form.triggers[0].rules[0].actions.slice(2).map(({ timer }) => timer), ['clue', 'next hint']);

    typeTimer(form, limit, 'clue');
    typeTimer(form, hint, ' ');
    assert.deepEqual(rejectedNames(form), [hint, limit]);
    removeTrigger(form, hint);
    assert.deepEqual([rejectedNames(form), limit.timer], [[], 'clue']);
});

test('a timer with no trigger or no start gets a hint', () => {
    const form = load({});
    addTrigger(form, 'turned_on');
    addTrigger(form, 'timer');
    addTrigger(form, 'timer');
    const [on, first, second] = form.triggers;
    assert.deepEqual([first.timer, second.timer], ['timer', 'timer 2']);
    const start = { type: 'start_timer', timer: 'bell', seconds: { value: 5 } };
    on.rules.push({ conditions: [], actions: [start, { type: 'cancel_timer', timer: 'gone' }] });
    assert.equal(startHint(form, start), 'no trigger runs when this timer finishes');
    assert.equal(startHint(form, on.rules[0].actions[1]), '');
    assert.equal(triggerHint(form, first), 'no rule starts this timer');

    addTrigger(form, 'timer');
    assert.equal(form.triggers[3].timer, 'bell');
    assert.deepEqual([startHint(form, start), triggerHint(form, form.triggers[3])], ['', '']);
    start.timer = '';
    assert.deepEqual([startHint(form, start), timerNames(form)], ['', ['timer', 'timer 2', 'bell', 'gone']]);
});

test('a rule can tell which setting changed, and its name follows a rename', () => {
    const changed = { message: 'changed_setting' };
    const form = load(combination);
    const settings = form.triggers.find(({ on }) => on === 'settings_changed');
    assert.deepEqual(blankCondition(form, 'settings_changed'), {
        not: false,
        left: changed,
        op: 'equals',
        right: { value: 'steps' },
    });
    assert.deepEqual(slotGroups(form, 'settings_changed', 'text').at(-1), {
        label: 'Settings change',
        options: [{ value: 'message:changed_setting', label: 'changed setting · choice' }],
    });
    settings.rules[0].conditions.push({
        not: false,
        left: { formula: { op: 'equals', args: [changed, { value: 'steps' }] } },
        op: 'is_yes',
    });
    settings.rules[0].conditions.push({
        not: false,
        left: changed,
        op: 'is_one_of',
        right: { value: ['cooldown', 'steps'] },
    });
    const steps = named(form.settings, 'steps');
    typeName(form, steps, 'colours');
    const [direct, inFormula, inList] = settings.rules[0].conditions;
    assert.deepEqual(direct.right, { value: 'colours' });
    assert.deepEqual(inFormula.left.formula.args[1], { value: 'colours' });
    assert.deepEqual(inList.right, { value: ['cooldown', 'colours'] });

    assert.ok(slotFits(form, 'settings_changed', changed, 'text'));
    assert.ok(!slotFits(form, 'message', changed, 'text'));
    assert.ok(!slotFits(form, 'settings_changed', { named: 'guess' }, 'text'));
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
