import {
    blankSlot,
    isNumeric,
    optionLabel,
    slotFits,
    slotFromKey,
    slotGroups,
    slotType,
    typeFits,
    valueKinds,
    valueTypes,
} from './game-editor-types.js';

export const triggerLabels = {
    message: "player's message",
    activated: 'turned on',
    deactivated: 'turned off',
};

const comparisons = {
    is_yes: { label: 'is yes', left: (type) => type === 'yes_no' },
    is_no: { label: 'is no', left: (type) => type === 'yes_no' },
    equals: { label: 'equals', left: () => true, right: 'left' },
    more_than: { label: 'is more than', left: isNumeric, right: 'number' },
    less_than: { label: 'is less than', left: isNumeric, right: 'number' },
    contains: { label: 'contains', left: (type) => type === 'text', right: 'text' },
    is_one_letter: { label: 'is one letter', left: (type) => type === 'text' },
    is_empty: { label: 'is empty', left: (type) => type === 'text' },
};

export const actionTypes = {
    send: {
        label: 'Send message',
        fields: [
            { key: 'text', kind: 'message', label: 'Message text' },
            { key: 'reply', kind: 'flag', label: 'as a reply', needsMessage: true },
        ],
    },
    react: {
        label: 'React',
        needsMessage: true,
        fields: [{ key: 'emoji', kind: 'slot', label: 'Emoji', type: () => 'text', blank: '👀' }],
    },
    set: {
        label: 'Set var',
        fields: [
            { key: 'var', kind: 'var', label: 'Var', type: () => null },
            {
                key: 'value',
                kind: 'slot',
                label: 'Value',
                before: 'to',
                type: (form, action) => slotType(form, { var: action.var }),
            },
        ],
    },
    increase: {
        label: 'Increase var',
        fields: [
            { key: 'var', kind: 'var', label: 'Var', type: () => 'number' },
            { key: 'by', kind: 'slot', label: 'Amount', before: 'by', type: () => 'number', blank: 1 },
        ],
    },
    deactivate: { label: 'Turn game off', fields: [] },
};

export const blankGame = () => ({ name: '', settings: [], vars: [], triggers: [] });

export const blankRule = () => ({ join: 'all', conditions: [], actions: [] });

export function gameFromServer(name, game) {
    const values = (kind) => {
        const { list, start } = valueKinds[kind];
        return game[list].map((item) => ({ ...item, [start]: item[start] ?? valueTypes[item.type].blank }));
    };
    return { name, settings: values('setting'), vars: values('var'), triggers: game.triggers };
}

export const gameToServer = ({ settings, vars, triggers }) => ({ settings, vars, triggers });

export const varOptions = (form, expected) =>
    form.vars
        .filter((item) => typeFits(expected, item.type))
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

export function rightType(form, condition) {
    const { right } = comparisons[condition.op];
    return right === 'left' ? slotType(form, condition.left) : right;
}

export function settleCondition(form, on, condition) {
    if (!comparisonFits(condition.op, slotType(form, condition.left))) {
        condition.op = firstComparison(form, condition.left);
    }
    if (!comparisons[condition.op].right) {
        delete condition.right;
        return;
    }
    const expected = rightType(form, condition);
    if (!condition.right || !slotFits(form, on, condition.right, expected)) {
        condition.right = slotFromKey('value', expected);
    }
}

export function blankCondition(form, on) {
    const first = slotGroups(form, on, null)[0]?.options[0];
    const left = on === 'message' ? { message: 'text' } : first && slotFromKey(first.value);
    if (!left) {
        return null;
    }
    const condition = { not: false, left, op: firstComparison(form, left) };
    settleCondition(form, on, condition);
    return condition;
}

export const actionFields = (on, type) =>
    actionTypes[type].fields.filter((field) => !field.needsMessage || on === 'message');

const blankFields = {
    message: () => '',
    flag: () => false,
    var: (form, action, field) => varOptions(form, field.type(form, action))[0]?.value ?? '',
    slot: blankSlot,
};

export function blankAction(form, on, type) {
    const action = { type };
    for (const field of actionFields(on, type)) {
        action[field.key] = blankFields[field.kind](form, action, field);
    }
    return action;
}

export function actionOptions(form, on, current) {
    return Object.entries(actionTypes)
        .filter(
            ([type, { needsMessage, fields }]) =>
                type === current ||
                ((!needsMessage || on === 'message') &&
                    fields.every((field) => field.kind !== 'var' || blankFields.var(form, {}, field) !== '')),
        )
        .map(([value, { label }]) => ({ value, label }));
}

export function settleAction(form, on, action) {
    for (const field of actionFields(on, action.type)) {
        if (field.kind === 'slot' && !slotFits(form, on, action[field.key], field.type(form, action))) {
            action[field.key] = blankSlot(form, action, field);
        }
    }
}
