import {
    blankSlot,
    isList,
    isNumeric,
    optionLabel,
    singleType,
    slotFits,
    slotFromKey,
    slotGroups,
    slotType,
    startOf,
    typeKey,
    valueKinds,
} from './game-editor-types.js';

export const triggerLabels = {
    message: "player's message",
    activated: 'turned on',
    deactivated: 'turned off',
};

const comparisons = {
    is_yes: { label: 'is yes', left: (type) => type === 'yes_no' },
    is_no: { label: 'is no', left: (type) => type === 'yes_no' },
    equals: {
        label: 'equals',
        left: (type) => !['yes_no', 'time', 'list'].includes(typeKey(type)),
        right: (type) => type,
    },
    more_than: { label: 'is more than', left: isNumeric, right: () => 'number' },
    less_than: { label: 'is less than', left: isNumeric, right: () => 'number' },
    contains: {
        label: 'contains',
        left: (type) => type === 'text' || isList(type),
        right: (type) => type && singleType(type),
    },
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
        fields: [{ key: 'emoji', kind: 'slot', label: 'Emoji', type: () => 'emoji', blank: '👀' }],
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
    deactivate: { label: 'Turn game off', fields: [] },
};

export const blankGame = () => ({ name: '', settings: [], vars: [], named: [], triggers: [] });

export const blankRule = () => ({ join: 'all', conditions: [], actions: [] });

export function gameFromServer(name, game) {
    const values = (kind) => {
        const { list, start } = valueKinds[kind];
        return game[list].map((item) => ({ ...item, [start]: item[start] ?? startOf(item.type) }));
    };
    return { name, settings: values('setting'), vars: values('var'), named: game.named, triggers: game.triggers };
}

export function gameToServer({ settings, vars, named, triggers }) {
    const withoutEmpty = (item) =>
        Object.fromEntries(Object.entries(item).filter(([, value]) => value !== null || startOf(item.type) !== null));
    return { settings: settings.map(withoutEmpty), vars: vars.map(withoutEmpty), named, triggers };
}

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
    if (!condition.right || !slotFits(form, on, condition.right, expected)) {
        condition.right = blankSlot(form, on, expected);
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
    var: (form, _on, _action, field) => varOptions(form, field)[0]?.value ?? '',
    slot: (form, on, action, field) =>
        field.blank === undefined ? blankSlot(form, on, field.type(form, action)) : { value: field.blank },
};

export function blankAction(form, on, type) {
    const action = { type };
    const fields = actionFields(on, type);
    for (const field of [
        ...fields.filter(({ kind }) => kind === 'var'),
        ...fields.filter(({ kind }) => kind !== 'var'),
    ]) {
        action[field.key] = blankFields[field.kind](form, on, action, field);
    }
    return action;
}

export function actionOptions(form, on, current) {
    return Object.entries(actionTypes)
        .filter(
            ([type, { needsMessage, fields }]) =>
                type === current ||
                ((!needsMessage || on === 'message') &&
                    fields.every((field) => field.kind !== 'var' || blankFields.var(form, on, {}, field) !== '')),
        )
        .map(([value, { label }]) => ({ value, label }));
}

export function settleAction(form, on, action) {
    for (const field of actionFields(on, action.type)) {
        if (field.kind === 'slot' && !slotFits(form, on, action[field.key], field.type(form, action))) {
            action[field.key] = blankFields.slot(form, on, action, field);
        }
    }
}
