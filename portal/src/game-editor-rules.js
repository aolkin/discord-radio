import { commandTypes } from './bot-commands.js';
import {
    blankSlot,
    changedSetting,
    firstFormula,
    isList,
    isNumeric,
    messageDetails,
    optionLabel,
    resultOptions,
    singleType,
    slotFits,
    slotFromKey,
    slotGroups,
    slotType,
    startOf,
    typeFromOption,
    typeKey,
    valueKinds,
} from './game-editor-types.js';

export const triggerLabels = {
    message: "player's message",
    activated: 'turned on',
    deactivated: 'turned off',
    timer: 'timer finishes',
    settings_changed: 'settings change',
};

export const triggerLabel = ({ on, timer }) => (on === 'timer' ? `timer '${timer}' finishes` : triggerLabels[on]);

const comparisons = {
    is_yes: { label: 'is yes', left: (type) => type === 'yes_no' },
    is_no: { label: 'is no', left: (type) => type === 'yes_no' },
    equals: {
        label: 'equals',
        left: (type) => !['yes_no', 'time', 'list'].includes(typeKey(type)),
        right: (type) => type,
    },
    matches: { label: 'matches', left: (type) => type === 'text', right: () => 'text' },
    is_one_of: {
        label: 'is one of',
        left: (type) => comparisons.equals.left(type) && !isNumeric(type),
        right: (type) => (type ? { list: type } : { list_of: null }),
    },
    more_than: { label: 'is more than', left: isNumeric, right: () => 'number' },
    less_than: { label: 'is less than', left: isNumeric, right: () => 'number' },
    contains: {
        label: 'contains',
        left: (type) => type === 'text' || isList(type),
        right: (type) => type && singleType(type),
    },
    contains_all_of: { label: 'contains all of', left: isList, right: (type) => type ?? { list_of: null } },
    is_one_letter: { label: 'is one letter', left: (type) => type === 'text' },
    is_empty: {
        label: 'is empty',
        left: (type) => !['number', 'duration', 'yes_no', 'choice'].includes(typeKey(type)),
    },
};

const varType = (form, action) => slotType(form, { var: action.var });

const varItemType = (form, action) => varType(form, action)?.list ?? null;

const listVar = (before) => ({ key: 'var', kind: 'var', label: 'Var', before, fits: isList });

const listItem = { key: 'value', kind: 'slot', label: 'Value', type: varItemType };

const delay = {
    key: 'delay',
    kind: 'slot',
    label: 'Wait',
    before: 'wait',
    after: 's',
    blankLabel: '0',
    type: () => 'number',
};

const seconds = (key, label, before) => ({ key, kind: 'slot', label, before, type: () => 'number', blank: 60 });

function commandFields({ command }) {
    return commandTypes[command].fields.map((control) => {
        const { key, label, type, options, optional, blankLabel = '(none)', braces } = control;
        const choice = Array.isArray(options) ? { choice: options } : 'text';
        const gameType = control.gameType ?? (type === 'number' ? type : choice);
        return {
            key,
            kind: 'slot',
            inFields: true,
            label,
            before: label,
            ...(gameType === 'text' && { control }),
            braces,
            type: () => gameType,
            ...(optional && { blankLabel }),
        };
    });
}

export const commandOptions = Object.entries(commandTypes).map(([value, { label }]) => ({ value, label }));

const timerField = { key: 'timer', kind: 'timer', label: 'Timer name' };

const emoji = { key: 'emoji', kind: 'slot', label: 'Emoji', type: () => 'emoji', blank: '👀' };

const roleFields = (before) => [
    { key: 'role', kind: 'slot', label: 'Role', type: () => 'role' },
    {
        key: 'user',
        kind: 'slot',
        label: 'User',
        before,
        type: () => 'user',
        start: (on) => (messageDetails.author.on.includes(on) ? { message: 'author' } : undefined),
    },
    delay,
];

export const actionTypes = {
    send: {
        label: 'Send message',
        fields: [
            { key: 'text', kind: 'message', label: 'Message text' },
            { key: 'reply', kind: 'flag', label: 'as a reply', needsMessage: true },
            delay,
        ],
    },
    react: {
        label: 'React',
        needsMessage: true,
        fields: [emoji, delay],
    },
    unreact: { label: 'Remove reaction', needsMessage: true, fields: [emoji, delay] },
    countdown: {
        label: 'Countdown',
        needsMessage: true,
        fields: [seconds('remaining', 'Seconds left'), seconds('total', 'Total seconds', 'of'), delay],
    },
    set: {
        label: 'Set var',
        fields: [
            { key: 'var', kind: 'var', label: 'Var', fits: (type) => !isList(type) },
            {
                key: 'value',
                kind: 'slot',
                label: 'Value',
                before: 'to',
                type: (form, action) => {
                    const type = varType(form, action);
                    return type && isList(type) ? null : type;
                },
            },
        ],
    },
    increase: {
        label: 'Increase var',
        fields: [
            { key: 'var', kind: 'var', label: 'Var', fits: isNumeric },
            { key: 'by', kind: 'slot', label: 'Amount', before: 'by', type: () => 'number', blank: 1 },
        ],
    },
    add: { label: 'Add to list', fields: [listItem, listVar('to')] },
    remove: { label: 'Remove from list', fields: [listItem, listVar('from')] },
    reset: { label: 'Reset var', fields: [{ key: 'var', kind: 'var', label: 'Var', fits: () => true }] },
    command: {
        label: 'Run bot command',
        fields: [{ key: 'command', kind: 'command', label: 'Command' }],
        moreFields: (action) => [...commandFields(action), delay],
        start: () => ({ command: 'advance', fields: {} }),
    },
    give_role: { label: 'Give role', fields: roleFields('to') },
    remove_role: { label: 'Remove role', fields: roleFields('from') },
    start_timer: {
        label: 'Start timer',
        gamesOnly: true,
        fields: [timerField, { ...seconds('seconds', 'Seconds', 'for'), after: 's' }],
    },
    cancel_timer: { label: 'Cancel timer', gamesOnly: true, fields: [timerField] },
    deactivate: { label: 'Turn this off', fields: [] },
    script: { label: 'Script', fields: [] },
    if: {
        label: 'If',
        fields: [],
        start: (form, on) => ({ condition: blankCondition(form, on), actions: [] }),
    },
};

export const blankGame = () => ({ name: '', settings: [], vars: [], named: [], triggers: [] });

export const blankRule = () => ({ join: 'all', conditions: [], actions: [] });

export const isScripted = (row) => 'script' in row || row.type === 'script';

export function valuesFromServer(saved) {
    const values = (kind) => {
        const { list, start } = valueKinds[kind];
        return saved[list].map((item) => ({ ...item, [start]: item[start] ?? startOf(item.type) }));
    };
    return { settings: values('setting'), vars: values('var'), named: saved.named };
}

export function valuesToServer({ settings, vars, named }) {
    const withoutEmpty = (item) =>
        Object.fromEntries(Object.entries(item).filter(([, value]) => value !== null || startOf(item.type) !== null));
    return { settings: settings.map(withoutEmpty), vars: vars.map(withoutEmpty), named };
}

export const gameFromServer = (name, game) => ({ name, ...valuesFromServer(game), triggers: game.triggers });

export const gameToServer = (form) => ({ ...valuesToServer(form), triggers: form.triggers });

export const putAside = new WeakMap();

export const varOptions = (form, { fits }) =>
    form.vars
        .filter((item) => fits(item.type))
        .map((item) => ({ value: item.name, label: optionLabel(item.name, item.type) }));

const comparisonFits = (op, type) => type === null || comparisons[op].left(type);

export function comparisonOptions(form, condition) {
    const type = slotType(form, condition.left);
    return Object.entries(comparisons)
        .filter(([op]) => op === condition.op || comparisonFits(op, type))
        .map(([value, { label }]) => ({ value, label }));
}

function firstComparison(form, left) {
    const type = slotType(form, left);
    return Object.keys(comparisons).find((op) => comparisonFits(op, type));
}

export const rightType = (form, condition) => comparisons[condition.op].right(slotType(form, condition.left));

export function settleCondition(form, on, condition) {
    if (!comparisonFits(condition.op, slotType(form, condition.left))) {
        condition.op = firstComparison(form, condition.left);
    }
    if (!comparisons[condition.op].right) {
        delete condition.right;
        return;
    }
    const expected = rightType(form, condition);
    const value = condition.right?.value;
    const carried = { value: Array.isArray(value) ? value[0] : [value] };
    condition.right =
        [condition.right, carried].find((slot) => slot && slotFits(form, on, slot, expected)) ??
        blankSlot(form, on, expected);
}

export function blankCondition(form, on) {
    const first = slotGroups(form, on, null)[0]?.options[0];
    const usual = { message: { message: 'text' }, dialogue: { message: 'text' }, settings_changed: changedSetting }[on];
    const left = usual ?? (first && slotFromKey(first.value));
    if (!left) {
        return null;
    }
    const condition = { not: false, left, op: firstComparison(form, left) };
    settleCondition(form, on, condition);
    return condition;
}

export function actionFields(on, action) {
    const { fields, moreFields } = actionTypes[action.type];
    return [...fields, ...(moreFields?.(action) ?? [])].filter((field) => !field.needsMessage || on === 'message');
}

export const fieldOwner = (action, field) => (field.inFields ? action.fields : action);

const maxIfs = 2;

const blankFields = {
    message: () => '',
    flag: () => false,
    var: (form, _on, _action, field) => varOptions(form, field)[0]?.value ?? '',
    slot: (form, on, action, field) =>
        field.start?.(on) ??
        (field.blank === undefined ? blankSlot(form, on, field.type(form, action)) : { value: field.blank }),
    timer: (form) => timerNames(form)[0] ?? 'timer',
};

export function blankAction(form, on, type, start) {
    const action = { type, ...(start ?? actionTypes[type].start?.(form, on)) };
    const fields = actionFields(on, action).filter(
        ({ kind, blankLabel }) => kind !== 'command' && blankLabel === undefined,
    );
    for (const field of [
        ...fields.filter(({ kind }) => kind === 'var'),
        ...fields.filter(({ kind }) => kind !== 'var'),
    ]) {
        fieldOwner(action, field)[field.key] = blankFields[field.kind](form, on, action, field);
    }
    return action;
}

export function actionOptions(form, on, current, ifs = 0) {
    const canBeIf = ifs < maxIfs && blankCondition(form, on) !== null;
    return Object.entries(actionTypes)
        .filter(
            ([type, { needsMessage, gamesOnly, fields }]) =>
                type === current ||
                (type !== 'script' &&
                    (type !== 'if' || canBeIf) &&
                    (!needsMessage || on === 'message') &&
                    (!gamesOnly || on !== 'dialogue') &&
                    fields.every((field) => field.kind !== 'var' || blankFields.var(form, on, {}, field) !== '')),
        )
        .map(([value, { label }]) => ({ value, label }));
}

export function settleAction(form, on, action) {
    for (const field of actionFields(on, action)) {
        if (field.kind === 'slot' && !slotFits(form, on, action[field.key], field.type(form, action))) {
            action[field.key] = blankFields.slot(form, on, action, field);
        }
    }
}

function switchOver(owner, key, start) {
    const current = owner[key];
    owner[key] = putAside.get(current) ?? start();
    putAside.delete(current);
    // Reads the new row back, because a reactive owner gives out its own version of it.
    putAside.set(owner[key], current);
}

export const hasPickers = (form, on, condition) => putAside.has(condition) || blankCondition(form, on) !== null;

export const switchCondition = (form, on, owner, key) =>
    switchOver(owner, key, () => (isScripted(owner[key]) ? blankCondition(form, on) : { script: '' }));

export const switchAction = (form, on, actions, index) =>
    switchOver(actions, index, () =>
        isScripted(actions[index]) ? blankAction(form, on, 'send') : { type: 'script', code: '' },
    );

export const switchFormula = (form, on, owner, key, expected) =>
    switchOver(owner, key, () => {
        if (isScripted(owner[key])) {
            return firstFormula(form, on, expected);
        }
        const types = resultOptions(expected).flatMap(({ options }) => options.map(({ value }) => value));
        const returns = types.includes('number') ? 'number' : typeFromOption(types[0] ?? 'text');
        return { script: { code: '', returns } };
    });

const allActions = (actions) => actions.flatMap((action) => [action, ...allActions(action.actions ?? [])]);

export const timerActions = (form) =>
    form.triggers
        .flatMap(({ rules }) => rules.flatMap(({ actions }) => allActions(actions)))
        .filter(({ type }) => type === 'start_timer' || type === 'cancel_timer');

export const timerTriggers = (form) => form.triggers.filter(({ on }) => on === 'timer');

export const timerNames = (form) => [
    ...new Set([...timerTriggers(form), ...timerActions(form)].map((node) => node.timer).filter((name) => name !== '')),
];
