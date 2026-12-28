import { valuesFromServer, valuesToServer } from './game-editor-rules.js';

function freeId(others) {
    const id = Math.random().toString(36).slice(2, 10);
    return id === '' || others.some((other) => other.id === id) ? freeId(others) : id;
}

const blankStep = (others) => ({ id: freeId(others), name: '', text: '', actions: [], choices: [] });

export const blankAnswer = () => ({ conditions: [], actions: [], goto: '' });

export const blankChoice = (others) => ({ id: freeId(others), label: '', ...blankAnswer() });

export const blankTyped = () => ({ label: 'Answer', answers: [blankAnswer()], no_match: '' });

export const blankDialogue = () => ({
    name: '',
    settings: [],
    vars: [],
    named: [],
    intro: '',
    steps: [blankStep([])],
});

export function dialogueFromServer(name, dialogue) {
    const values = valuesFromServer(dialogue);
    const vars = values.vars.map((item) => ({ ...item, shared: item.shared ?? false }));
    const steps = dialogue.steps.map((step) => ({ ...step, name: step.name ?? '' }));
    return { name, ...values, vars, intro: dialogue.intro, steps };
}

export const dialogueToServer = (form) => ({ ...valuesToServer(form), intro: form.intro, steps: form.steps });

const labelLength = 40;

export function stepLabel(steps, step) {
    const label = step.name?.trim() || step.text.trim().replace(/\s+/g, ' ');
    if (label === '') {
        return `Step ${steps.indexOf(step) + 1}`;
    }
    return label.length > labelLength ? `${label.slice(0, labelLength).trimEnd()}…` : label;
}

export const exits = ({ choices, typed }) => [
    ...choices.map((exit, index) => ({ exit, place: `choice ${index + 1}` })),
    ...(typed?.answers ?? []).map((exit, index) => ({ exit, place: `typed answer ${index + 1}` })),
];

export const hasStep = (form, id) => form.steps.some((step) => step.id === id);

export const endsConversation = (step) => !step.typed && step.choices.length === 0;

const emptyTexts = (step) =>
    [
        { place: 'text', text: step.text },
        ...step.choices.map(({ label }, index) => ({ place: `button of choice ${index + 1}`, text: label })),
        ...(step.typed
            ? [
                  { place: 'button for typing an answer', text: step.typed.label },
                  { place: 'reply if no answer fits', text: step.typed.no_match },
              ]
            : []),
    ].filter(({ text }) => text.trim() === '');

export function stepErrors(form) {
    const errorAt = (problem, placesIn) => {
        const found = form.steps.flatMap((step) => {
            const places = placesIn(step).map(({ place }) => place);
            return places.length > 0 ? [`'${stepLabel(form.steps, step)}' (${places.join(', ')})`] : [];
        });
        return found.length > 0 ? [`${problem} ${found.join(', ')}`] : [];
    };
    return [
        ...(form.intro.trim() === '' ? ['Fill in the text above the Start button'] : []),
        ...(form.steps.length === 0 ? ['Add a step'] : []),
        ...errorAt('Fill in the empty texts in', emptyTexts),
        ...errorAt('Pick the next step in', (step) => exits(step).filter(({ exit }) => !hasStep(form, exit.goto))),
    ];
}

export function addStep(form) {
    const step = blankStep(form.steps);
    form.steps.push(step);
    return step.id;
}

const isHidden = ({ path }) => path[0] === 'steps' && (path[2] === 'position' || path.at(-1) === 'id');

const placeOf = ({ position }) => `${position?.x},${position?.y}`;

const hasMovedSteps = (saved, form) =>
    form.steps.some((step) => {
        const before = saved.steps.find(({ id }) => id === step.id);
        return before !== undefined && placeOf(before) !== placeOf(step);
    });

function withNextStepLabel({ steps }, path, value) {
    const labelOf = (id) => {
        const next = steps.find((step) => step.id === id);
        return next ? stepLabel(steps, next) : '';
    };
    if (path.at(-1) === 'goto') {
        return labelOf(value);
    }
    return value?.goto === undefined ? value : { ...value, goto: labelOf(value.goto) };
}

const partAt = (value, part) => part.reduce((at, key) => at?.[key], value);

// A step's choices and typed answer have review blocks of their own, also when the whole step was added or removed.
function withParts(change) {
    const { path, saved, form } = change;
    const row = form ?? saved;
    let parts = [];
    if (path[0] === 'steps' && path.length === 2) {
        parts = [...row.choices.map((_, index) => ['choices', index]), ...(row.typed ? [['typed']] : [])];
    } else if (path.length === 3 && path[2] === 'typed') {
        parts = row.answers.map((_, index) => ['answers', index]);
    }
    return [
        change,
        ...parts.flatMap((part) =>
            withParts({ path: [...path, ...part], saved: partAt(saved, part), form: partAt(form, part) }),
        ),
    ];
}

// Shows moved steps as one change, however many moved, and next steps by their labels.
export function stepChanges(changes, saved, form) {
    const shown = changes
        .filter((change) => !isHidden(change))
        .flatMap(withParts)
        .map((change) => ({
            path: change.path,
            saved: withNextStepLabel(saved, change.path, change.saved),
            form: withNextStepLabel(form, change.path, change.form),
        }));
    return hasMovedSteps(saved, form) ? [...shown, { path: ['graph'], form: 'steps moved' }] : shown;
}
