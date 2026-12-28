import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';
import {
    addStep,
    dialogueFromServer,
    dialogueToServer,
    stepChanges,
    stepErrors,
    stepLabel,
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
    const steps = body.steps.map((step) => ({ name: '', ...step }));
    assert.deepEqual(dialogueToServer(load()), { ...body, vars, steps });
});

test('renaming a value reaches the intro and the steps', () => {
    const form = load();
    const [riddle, answer] = form.settings;
    const [riddleStep] = form.steps.filter((step) => step.id === 'riddle');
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

test('a step is called by its name, its text or its place', () => {
    const steps = [
        { name: ' gate ', text: 'Halt' },
        { name: '', text: ' "A city,\n  for those who can answer me." Go on ' },
        { name: '', text: '' },
    ];
    assert.deepEqual(
        steps.map((step) => stepLabel(steps, step)),
        ['gate', '"A city, for those who can answer me." G…', 'Step 3'],
    );
});

test('a missing next step and an empty text are errors', () => {
    const form = load();
    const [gate, , riddle] = form.steps;
    assert.deepEqual(stepErrors(form), []);
    form.steps.splice(form.steps.indexOf(riddle), 1);
    gate.choices[0].label = ' ';
    gate.choices[2].goto = '';
    const next = `Pick the next step in '"What do you want?"' (choice 2, choice 3)`;
    assert.deepEqual(stepErrors(form), [`Fill in the empty texts in '"What do you want?"' (button of choice 1)`, next]);
    gate.choices[0].label = 'Ask';
    gate.choices[1].goto = addStep(form);
    gate.choices[2].goto = addStep(form);
    assert.notEqual(gate.choices[1].goto, gate.choices[2].goto);
    assert.deepEqual(stepErrors(form), ["Fill in the empty texts in 'Step 5' (text), 'Step 6' (text)"]);
    form.steps = load().steps;
    form.intro = ' ';
    assert.deepEqual(stepErrors(form), ['Fill in the text above the Start button']);
});

test('a dialogue is offered only what works without a chat message', () => {
    const form = load();
    const actions = actionOptions(form, 'dialogue', 'send').map(({ value }) => value);
    assert.ok(actions.includes('add_role') && actions.includes('deactivate'));
    for (const action of ['react', 'unreact', 'countdown']) {
        assert.ok(!actions.includes(action), action);
    }
    const details = slotGroups(form, 'dialogue', null).find(({ label }) => label === 'Player').options;
    assert.deepEqual(
        details.map(({ value }) => value),
        ['message:text', 'message:author'],
    );
});

test('the review shows moved steps as one change, next steps by their labels, and no ids', () => {
    const step = (id, x) => ({ id, name: `the ${id}`, text: '', position: { x, y: 0 } });
    const saved = { steps: [step('a', 0), step('b', 300), step('c', 600)] };
    const text = { path: ['steps', 0, 'text'], saved: 'before', form: 'after' };
    const goto = { path: ['steps', 0, 'choices', 0, 'goto'], saved: 'b', form: 'c' };
    const added = { path: ['steps', 0, 'choices', 1], saved: undefined, form: { label: 'Go', goto: 'gone' } };
    const changes = [
        text,
        goto,
        added,
        { path: ['steps', 1, 'id'], saved: 'b', form: 'c' },
        { path: ['steps', 1, 'position', 'x'], saved: 300, form: 600 },
    ];
    const shown = [
        text,
        { ...goto, saved: 'the b', form: 'the c' },
        { ...added, form: { label: 'Go', goto: '' } },
    ];
    assert.deepEqual(stepChanges(changes, saved, { steps: [step('a', 0), step('c', 600)] }), shown);
    assert.deepEqual(stepChanges(changes, saved, { steps: [step('a', 0), step('c', 610)] }), [
        ...shown,
        { path: ['graph'], form: 'steps moved' },
    ]);
});

test('the review of an added or removed step has its choices and typed answers', () => {
    const { steps } = load();
    const riddle = steps.findIndex(({ id }) => id === 'riddle');
    const change = { path: ['steps', riddle], saved: undefined, form: steps[riddle] };
    const paths = ({ path }) => path.slice(2).join('/');
    const parts = ['', 'choices/0', 'typed', 'typed/answers/0'];
    const added = stepChanges([change], { steps: [] }, { steps });
    assert.deepEqual(added.map(paths), parts);
    assert.equal(added[1].form.goto, '"What do you want?"');
    const removed = stepChanges([{ ...change, saved: change.form, form: undefined }], { steps }, { steps: [] });
    assert.deepEqual(removed.map(paths), parts);
    assert.equal(removed[1].saved.goto, '"What do you want?"');
});
