import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';
import {
    addStep,
    dialogueFromServer,
    dialogueToServer,
    removeStep,
    stepErrors,
    typeStepName,
} from '../src/dialogue-editor-steps.js';
import { typeName, unusedNamed } from '../src/game-editor-names.js';
import { actionOptions } from '../src/game-editor-rules.js';
import { slotGroups } from '../src/game-editor-types.js';

const gatekeeper = JSON.parse(
    readFileSync(new URL('../../examples/dialogues/gatekeeper.json', import.meta.url), 'utf8'),
);
const load = () => dialogueFromServer('test', structuredClone(gatekeeper));

test('a saved dialogue saves back the same', () => {
    const { name, ...body } = gatekeeper;
    const vars = body.vars.map((item) => ({ shared: false, ...item }));
    assert.deepEqual(dialogueToServer(load()), { ...body, vars });
});

test('renaming a value reaches the intro and the steps', () => {
    const form = load();
    const [riddle, answer] = form.settings;
    const [riddleStep] = form.steps.filter((step) => step.name === 'riddle');
    form.named.push({ name: 'hint', formula: { setting: 'answer' } });
    assert.deepEqual(unusedNamed(form), form.named);
    form.intro = 'Hint: {hint}';
    assert.deepEqual(unusedNamed(form), []);
    form.steps[0].choices[0].label = '{answer}';
    riddleStep.typed.no_match = '{answer}!';

    typeName(form, riddle, 'question');
    typeName(form, answer, 'word');
    typeName(form, form.named[0], 'clue');
    assert.equal(form.intro, 'Hint: {clue}');
    assert.equal(form.steps[0].choices[0].label, '{word}');
    assert.equal(riddleStep.text, '"{question}"');
    assert.equal(riddleStep.typed.no_match, '{word}!');
    assert.deepEqual(riddleStep.typed.answers[0].conditions[0].right, { setting: 'word' });
});

test('renaming a step reaches every way to it, and a removed step is an error where it is used', () => {
    const form = load();
    const [gate, , riddle, asleep] = form.steps;

    typeStepName(form, gate, 'riddle');
    assert.equal(gate.name, 'gate');
    assert.deepEqual(stepErrors(form), ["The new name of step 'gate' must be unused and not empty"]);
    typeStepName(form, gate, 'gate');
    assert.deepEqual(stepErrors(form), []);
    typeStepName(form, gate, 'riddle');
    typeStepName(form, riddle, 'question');
    assert.equal(gate.name, 'riddle');
    assert.equal(gate.choices[1].goto, 'question');
    assert.equal(asleep.choices[0].goto, 'riddle');

    typeStepName(form, asleep, 'dozing');
    assert.equal(riddle.timeout.goto, 'dozing');
    assert.deepEqual(stepErrors(form), []);
    removeStep(form, form.steps.indexOf(asleep));
    assert.deepEqual(stepErrors(form), ["Step 'question', timeout: there is no step 'dozing'"]);
    riddle.timeout.goto = addStep(form);
    assert.deepEqual(stepErrors(form), []);
});

test('a dialogue is offered only what works without a chat message', () => {
    const form = load();
    const actions = actionOptions(form, 'dialogue', 'send').map(({ value }) => value);
    assert.ok(actions.includes('give_role') && actions.includes('deactivate'));
    for (const action of ['react', 'unreact', 'countdown', 'start_timer', 'cancel_timer']) {
        assert.ok(!actions.includes(action), action);
    }
    const details = slotGroups(form, 'dialogue', null).find(({ label }) => label === 'Player').options;
    assert.deepEqual(
        details.map(({ value }) => value),
        ['message:text', 'message:author'],
    );
});
