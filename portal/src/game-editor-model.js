const isNumeric = (type) => type === 'number' || type === 'duration';

// `input` names the input in the #game-value template that edits the type.
export const valueTypes = {
    text: { label: 'text', blank: '', input: 'text' },
    number: { label: 'number', blank: 0, input: 'number' },
    duration: { label: 'duration (s)', blank: 0, input: 'number', unit: 'seconds' },
    yes_no: { label: 'yes/no', blank: false, input: 'yes_no' },
};

export const triggerLabels = {
    message: "player's message",
    activated: 'turned on',
    deactivated: 'turned off',
};

const messageDetails = {
    text: { name: 'message text', type: 'text' },
};

export const valueKinds = {
    setting: { list: 'settings', start: 'default', startLabel: 'Default', label: 'Settings' },
    var: { list: 'vars', start: 'initial', startLabel: 'Initial value', label: 'Vars' },
};

// `right` is the type of the value to compare with: `left` means the left slot's own type.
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
        return (game[list] ?? []).map((item) => ({ ...item, [start]: item[start] ?? valueTypes[item.type].blank }));
    };
    const rule = ({ join = 'all', conditions = [], actions = [] }) => ({
        join,
        conditions: conditions.map((condition) => ({ not: false, ...condition })),
        actions: actions.map((action) => (action.type === 'send' ? { reply: false, ...action } : { ...action })),
    });
    return {
        name,
        settings: values('setting'),
        vars: values('var'),
        triggers: (game.triggers ?? []).map(({ on, rules = [] }) => ({ on, rules: rules.map(rule) })),
    };
}

export const gameToServer = ({ settings, vars, triggers }) => ({ settings, vars, triggers });

const findValue = (form, kind, name) => form[valueKinds[kind].list].find((item) => item.name === name);

const slotSource = (slot) => Object.entries(slot)[0];

export const slotKey = (slot) => ('value' in slot ? 'value' : slotSource(slot).join(':'));

export function slotFromKey(key, expected) {
    if (key === 'value') {
        return { value: valueTypes[expected ?? 'text'].blank };
    }
    const split = key.indexOf(':');
    return { [key.slice(0, split)]: key.slice(split + 1) };
}

const typeOfTyped = (value) => ({ number: 'number', boolean: 'yes_no' })[typeof value] ?? 'text';

/** The input for a typed value. A null type takes the value as it is. */
export const typedInput = (value, type) => valueTypes[type ?? typeOfTyped(value)].input;

/** The slot's type, or null when it reads a game value that is gone. */
export function slotType(form, slot) {
    const [kind, name] = slotSource(slot);
    if (kind === 'value') {
        return typeOfTyped(name);
    }
    return (kind === 'message' ? messageDetails[name].type : findValue(form, kind, name)?.type) ?? null;
}

// An `expected` type of null accepts every type.
const typeFits = (expected, type) =>
    type !== null && (expected === null || type === expected || (isNumeric(type) && isNumeric(expected)));

export const typedFits = (value, expected) => typeFits(expected, typeOfTyped(value));

export const slotFits = (form, on, slot, expected) =>
    typeFits(expected, slotType(form, slot)) && (!('message' in slot) || on === 'message');

const optionLabel = (name, type) => `${name} · ${valueTypes[type].label}`;

const valueOptions = (form, kind, expected) =>
    form[valueKinds[kind].list]
        .filter((item) => typeFits(expected, item.type))
        .map((item) => ({ value: slotKey({ [kind]: item.name }), label: optionLabel(item.name, item.type) }));

export function slotGroups(form, on, expected) {
    const details = on === 'message' ? Object.entries(messageDetails) : [];
    const groups = [
        ...Object.entries(valueKinds).map(([kind, { label }]) => ({
            label,
            options: valueOptions(form, kind, expected),
        })),
        {
            label: 'Message',
            options: details
                .filter(([, detail]) => typeFits(expected, detail.type))
                .map(([key, { name, type }]) => ({ value: slotKey({ message: key }), label: optionLabel(name, type) })),
        },
    ];
    return groups.filter((group) => group.options.length > 0);
}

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

/** The type the right slot must have, or null for any type. */
export function rightType(form, condition) {
    const { right } = comparisons[condition.op];
    return right === 'left' ? slotType(form, condition.left) : right;
}

/** Resets the comparison and the right slot when they no longer fit. */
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

/** A new condition on the first value the rule can read, or null when there is none. */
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

const blankSlot = (form, action, field) =>
    field.blank === undefined ? slotFromKey('value', field.type(form, action)) : { value: field.blank };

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

/** Actions that can run under the trigger and have a var to change, if they need one. */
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

/** Resets the slots that no longer fit the action's var. */
export function settleAction(form, on, action) {
    for (const field of actionFields(on, action.type)) {
        if (field.kind === 'slot' && !slotFits(form, on, action[field.key], field.type(form, action))) {
            action[field.key] = blankSlot(form, action, field);
        }
    }
}

const braces = /\{([^}]*)\}/g;

const allValues = (form) => [...form.settings, ...form.vars];

function nameAllowed(form, item, name) {
    const others = [...Object.values(messageDetails), ...allValues(form).filter((other) => other !== item)];
    return name !== '' && !/[{}]/.test(name) && !others.some((other) => other.name === name);
}

function renameReads(node, kind, from, to) {
    for (const [key, child] of Object.entries(node)) {
        if (key === kind && child === from) {
            node[key] = to;
        } else if (key === 'text' && typeof child === 'string') {
            node[key] = child.replace(braces, (whole, inner) => (inner.trim() === from ? `{${to}}` : whole));
        } else if (child !== null && typeof child === 'object') {
            renameReads(child, kind, from, to);
        }
    }
}

function renameValue(form, kind, item, to) {
    renameReads(form.triggers, kind, item.name, to);
    item.name = to;
}

export const rejectedNames = (form) => allValues(form).filter((item) => item.rejectedName !== undefined);

/** Applies each typed name that is now allowed. A name that is not stays in `rejectedName`. */
function settleNames(form) {
    for (const [kind, { list }] of Object.entries(valueKinds)) {
        for (const item of form[list]) {
            if (item.rejectedName !== undefined && nameAllowed(form, item, item.rejectedName)) {
                renameValue(form, kind, item, item.rejectedName);
                delete item.rejectedName;
            }
        }
    }
}

export function typeName(form, item, text) {
    item.rejectedName = text.trim();
    settleNames(form);
}

export function removeValue(form, kind, item) {
    const list = form[valueKinds[kind].list];
    list.splice(list.indexOf(item), 1);
    settleNames(form);
}

export function addValue(form, kind) {
    const taken = allValues(form).flatMap((item) => [item.name, item.rejectedName]);
    const base = `new ${kind}`;
    let name = base;
    for (let count = 2; taken.includes(name); count++) {
        name = `${base} ${count}`;
    }
    const type = kind === 'var' ? 'number' : 'text';
    const { list, start } = valueKinds[kind];
    form[list].push({ name, type, [start]: valueTypes[type].blank });
}

export function retypeValue(kind, item, type) {
    const { start } = valueKinds[kind];
    item.type = type;
    if (!typedFits(item[start], type)) {
        item[start] = valueTypes[type].blank;
    }
}
