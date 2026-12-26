import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';
import {
    actionOptions,
    addOption,
    addTrigger,
    addValue,
    blankAction,
    blankCondition,
    blankFormula,
    canBeNamed,
    comparisonOptions,
    firstFormula,
    gameFromServer,
    gameToServer,
    hasPickers,
    operationOptions,
    rejectedNames,
    removeOption,
    removeTrigger,
    removeValue,
    renameOption,
    resultOptions,
    retypeValue,
    settleAction,
    saveAsNamed,
    settleCondition,
    settleFormula,
    slotFits,
    slotFromKey,
    slotGroups,
    startHint,
    switchAction,
    switchCondition,
    switchFormula,
    timerNames,
    triggerHint,
    typeOption,
    typeOptions,
    typedInput,
    typedFits,
    typeName,
    typeTimer,
    unusedNamed,
} from '../src/game-editor-model.js';
import { commandTypes } from '../src/bot-commands.js';
import gameCommands from '../src/game-commands.json' with { type: 'json' };
import { currentValues, settingsFilledIn, settingsForm } from '../src/game-settings.js';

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
    assert.deepEqual(rule.conditions[1], board.triggers[1].rules[0].conditions[1]);
    assert.deepEqual(rule.actions[2], board.triggers[1].rules[0].actions[2]);
    assert.deepEqual(unusedNamed(form), []);
    assert.ok(!actionOptions(form, 'message', 'send').some(({ value }) => value === 'script'));

    assert.ok(slotFits(form, 'message', rule.actions[1].delay, 'number'));
    assert.ok(!slotFits(form, 'message', rule.actions[1].delay, 'yes_no'));
    assert.ok(slotFits(form, 'turned_on', { named: 'board' }, 'text'));
    const [, , timer] = form.triggers;
    assert.equal(triggerHint(form, timer), '');

    rule.actions.push({ type: 'script', code: 'add("guessed", "guessed"); "guessed".remove("guessed"); vars["guessed" + 1];' });
    typeName(form, named(form.settings, 'message'), 'the "secret"');
    typeName(form, named(form.vars, 'guessed'), 'tried');
    typeName(form, named(form.named, 'board'), 'shown');
    typeTimer(form, form.triggers[2], 'clue');
    const { code } = named(form.named, 'shown').formula.script;
    assert.ok(code.includes('settings["the \\"secret\\""].chars()') && code.includes('vars["tried"].contains'));
    assert.equal(rule.conditions[1].script, '!vars["tried"].contains(message.text.to_lower())');
    assert.ok(rule.actions[2].code.includes('named["shown"] == settings["the \\"secret\\""]'));
    assert.ok(rule.actions[2].code.includes('start_timer("clue", 30)'));
    assert.equal(rule.actions[3].code, 'add("tried", "guessed"); "guessed".remove("guessed"); vars["guessed" + 1];');
    assert.deepEqual([triggerHint(form, timer), unusedNamed(form)], ['', []]);

    form.named = [{ name: 'shown', formula: { value: 1 } }];
    const unusedWith = (code) => {
        form.triggers = [{ on: 'message', rules: [{ conditions: [{ script: code }], actions: [] }] }];
        return unusedNamed(form).length;
    };
    for (const code of ['named.shown', 'named?.shown', 'named[`shown`]', 'let name = "shown"; named[name]']) {
        assert.equal(unusedWith(code), 0, code);
    }
    assert.deepEqual([unusedWith('named.shown_2'), unusedWith('"shown"')], [1, 1]);
});

test('the advanced switch puts pickers aside, and renames still reach them', () => {
    const form = load(board);
    const [, { rules }, timer] = form.triggers;
    const [{ conditions, actions }] = rules;

    const row = conditions[0];
    switchCondition(form, 'message', conditions, 0);
    assert.deepEqual(Object.keys(conditions[0]), ['script']);
    conditions[0].script = 'vars["guessed"].is_empty()';
    typeName(form, named(form.vars, 'guessed'), 'tried');
    switchCondition(form, 'message', conditions, 0);
    assert.equal(conditions[0], row);
    switchCondition(form, 'message', conditions, 0);
    assert.equal(conditions[0].script, 'vars["tried"].is_empty()');

    const inner = { type: 'start_timer', timer: 'hint', seconds: { var: 'tried' } };
    actions.push({ type: 'if', condition: { not: false, left: { var: 'tried' }, op: 'is_empty' }, actions: [inner] });
    switchCondition(form, 'message', actions[3], 'condition');
    switchCondition(form, 'message', actions[3], 'condition');
    switchAction(form, 'message', actions, 3);
    assert.deepEqual([actions[3].type, actions[3].code.includes('send(')], ['script', true]);
    typeName(form, named(form.vars, 'tried'), 'letters');
    typeTimer(form, timer, 'clue');
    switchAction(form, 'message', actions, 3);
    assert.deepEqual(actions[3], {
        type: 'if',
        condition: { not: false, left: { var: 'letters' }, op: 'is_empty' },
        actions: [{ type: 'start_timer', timer: 'clue', seconds: { var: 'letters' } }],
    });

    // A row that was saved as a script has nothing put aside, so it starts with new pickers.
    switchAction(form, 'message', actions, 2);
    assert.equal(actions[2].type, 'send');
    const empty = load({ triggers: [] });
    assert.deepEqual(
        [hasPickers(empty, 'turned_on', { script: 'true' }), hasPickers(empty, 'message', { script: 'true' })],
        [false, true],
    );
});

test('a scripted formula has a result type that fits its slot', () => {
    const form = load(board);
    const types = (expected, current) =>
        resultOptions(expected, current).flatMap(({ options }) => options.map(({ value }) => value));
    assert.deepEqual(types('number'), ['number', 'duration']);
    assert.deepEqual(types('yes_no', 'text'), ['text', 'yes_no']);
    assert.deepEqual(types({ list_of: 'user' }), ['list:user']);
    assert.ok(types(null).includes('list:time') && !types(null).includes('choice'));

    const owner = {};
    for (const [expected, returns] of [
        [null, 'number'],
        ['duration', 'number'],
        ['emoji', 'text'],
        [{ list_of: null }, { list: 'text' }],
    ]) {
        owner.value = firstFormula(form, 'message', expected);
        switchFormula(form, 'message', owner, 'value', expected);
        assert.deepEqual(owner.value.script.returns, returns);
        assert.ok(slotFits(form, 'message', owner.value, expected));
    }
    switchFormula(form, 'message', owner, 'value', { list_of: null });
    assert.ok(owner.value.formula);

    const item = named(form.named, 'length');
    switchFormula(form, 'message', item, 'formula', null);
    assert.ok(item.formula.formula);
    saveAsNamed(form, owner, 'value', 'saved');
    assert.deepEqual(owner.value, { named: 'saved' });
});
