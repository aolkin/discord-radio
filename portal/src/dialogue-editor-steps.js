import { freeName } from './game-editor-names.js';
import { valuesFromServer, valuesToServer } from './game-editor-rules.js';

const blankStep = (name) => ({ name, text: '', actions: [], choices: [] });

export const blankAnswer = () => ({ conditions: [], actions: [], goto: '' });

export const blankChoice = () => ({ label: '', ...blankAnswer() });

export const blankTyped = () => ({ label: 'Answer', answers: [blankAnswer()], no_match: '' });

export const blankTimeout = () => ({ seconds: { value: 60 }, goto: '' });

export const blankDialogue = () => ({
    name: '',
    settings: [],
    vars: [],
    named: [],
    intro: '',
    steps: [blankStep('start')],
});

export function dialogueFromServer(name, dialogue) {
    const values = valuesFromServer(dialogue);
    const vars = values.vars.map((item) => ({ ...item, shared: item.shared ?? false }));
    return { name, ...values, vars, intro: dialogue.intro, steps: dialogue.steps };
}

export const dialogueToServer = (form) => ({ ...valuesToServer(form), intro: form.intro, steps: form.steps });

const exits = ({ choices, typed, timeout }) => [
    ...choices.map((exit, index) => ({ exit, place: `choice ${index + 1}` })),
    ...(typed?.answers ?? []).map((exit, index) => ({ exit, place: `typed answer ${index + 1}` })),
    ...(timeout ? [{ exit: timeout, place: 'timeout' }] : []),
];

export const hasStep = (form, name) => form.steps.some((step) => step.name === name);

export function stepErrors(form) {
    const rejected = form.steps
        .filter((step) => step.rejectedName !== undefined)
        .map(({ name }) => `The new name of step '${name}' must be unused and not empty`);
    const lost = form.steps.flatMap((step) =>
        exits(step)
            .filter(({ exit }) => !hasStep(form, exit.goto))
            .map(({ exit, place }) => {
                const problem = exit.goto === '' ? 'pick the next step' : `there is no step '${exit.goto}'`;
                return `Step '${step.name}', ${place}: ${problem}`;
            }),
    );
    return [...(form.steps.length === 0 ? ['Add a step'] : []), ...rejected, ...lost];
}

function settleSteps(form) {
    const step = form.steps.find(
        (one) => one.rejectedName && !form.steps.some((other) => other !== one && other.name === one.rejectedName),
    );
    if (!step) {
        return;
    }
    for (const { exit } of form.steps.flatMap(exits)) {
        if (exit.goto === step.name) {
            exit.goto = step.rejectedName;
        }
    }
    step.name = step.rejectedName;
    delete step.rejectedName;
    settleSteps(form);
}

export function typeStepName(form, step, text) {
    step.rejectedName = text.trim();
    settleSteps(form);
}

export function addStep(form) {
    const taken = form.steps.flatMap(({ name, rejectedName }) => [name, rejectedName]);
    const step = blankStep(freeName('new step', taken));
    form.steps.push(step);
    return step.name;
}

export function removeStep(form, index) {
    form.steps.splice(index, 1);
    settleSteps(form);
}
