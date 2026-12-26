const isNumeric = (type) => type === 'number' || type === 'duration';

export const valueTypes = {
    text: { label: 'text', phrase: 'text', blank: '' },
    number: { label: 'number', phrase: 'a number', blank: 0 },
    duration: { label: 'duration (s)', phrase: 'a duration', blank: 0 },
    yes_no: { label: 'yes/no', phrase: 'a yes/no value', blank: false },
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
export const comparisons = {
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

let lastId = 0;

const withId = (item) => {
    lastId += 1;
    return { id: lastId, ...item };
};

export const blankGame = () => ({ name: '', settings: [], vars: [], triggers: [] });

export const blankRule = () => withId({ join: 'all', conditions: [], actions: [] });

export function gameFromServer(name, game) {
    const values = (kind) => {
        const { list, start } = valueKinds[kind];
        return (game[list] ?? []).map((item) =>
            withId({ ...item, [start]: item[start] ?? valueTypes[item.type].blank }),
        );
    };
    const rule = ({ join = 'all', conditions = [], actions = [] }) =>
        withId({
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

export function gameToServer(form) {
    const withoutId = ({ id, rejectedName, ...item }) => item;
    return {
        settings: form.settings.map(withoutId),
        vars: form.vars.map(withoutId),
        triggers: form.triggers.map((trigger) => ({ ...trigger, rules: trigger.rules.map(withoutId) })),
    };
}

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

export function slotName(slot) {
    const [kind, name] = slotSource(slot);
    return kind === 'message' ? messageDetails[name].name : name;
}

const typeOfTyped = (value) => ({ number: 'number', boolean: 'yes_no' })[typeof value] ?? 'text';

/** The slot's type, or null when it reads a game value that is gone. */
export function slotType(form, slot) {
    const [kind, name] = slotSource(slot);
    if (kind === 'value') {
        return typeOfTyped(name);
    }
    return (kind === 'message' ? messageDetails[name].type : findValue(form, kind, name)?.type) ?? null;
}

// An `expected` type of null accepts every type.
const typeFits = (expected, type) => expected === null || type === expected || (isNumeric(type) && isNumeric(expected));

// Alpine reads an emptied number input as null.
export function typedProblem(value, expected) {
    if ((value === '' || value === null) && isNumeric(expected)) {
        return 'a number is missing';
    }
    const type = typeOfTyped(value);
    return typeFits(expected, type)
        ? ''
        : `${JSON.stringify(value)} is ${valueTypes[type].phrase}, not ${valueTypes[expected].phrase}`;
}

export function slotProblem(form, on, slot, expected) {
    if ('value' in slot) {
        return typedProblem(slot.value, expected);
    }
    const name = `'${slotName(slot)}'`;
    const type = slotType(form, slot);
    if (type === null) {
        return `there is no ${slotSource(slot)[0]} ${name}`;
    }
    if ('message' in slot && on !== 'message') {
        return `${name} needs a player's message`;
    }
    return typeFits(expected, type) ? '' : `${name} is ${valueTypes[type].phrase}, not ${valueTypes[expected].phrase}`;
}

const optionLabel = (name, type) => `${name} · ${valueTypes[type].label}`;

const valueOptions = (form, kind, expected) =>
    form[valueKinds[kind].list]
        .filter((item) => typeFits(expected, item.type))
        .map((item) => ({ value: slotKey({ [kind]: item.name }), label: optionLabel(item.name, item.type) }));

/** The picker's options that fit, plus the slot's current pick when it no longer does. */
export function slotGroups(form, on, expected, current) {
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
    if (current && slotKey(current) !== 'value' && slotProblem(form, on, current, expected) !== '') {
        const type = slotType(form, current);
        const label = type === null ? `${slotName(current)} (gone)` : optionLabel(slotName(current), type);
        groups.unshift({ label: 'Pick another value', options: [{ value: slotKey(current), label }] });
    }
    return groups.filter((group) => group.options.length > 0);
}

export function varProblem(form, name, expected) {
    return name === '' ? 'no var is picked' : slotProblem(form, null, { var: name }, expected);
}

export function varOptions(form, expected, current) {
    const options = form.vars
        .filter((item) => typeFits(expected, item.type))
        .map((item) => ({ value: item.name, label: optionLabel(item.name, item.type) }));
    if (varProblem(form, current, expected) === '') {
        return options;
    }
    const type = slotType(form, { var: current });
    const gone = current === '' ? 'Pick a var' : `${current} (gone)`;
    return [{ value: current, label: type === null ? gone : optionLabel(current, type) }, ...options];
}

const comparisonFits = (op, type) => type === null || comparisons[op].left(type);

export function comparisonProblem(form, condition) {
    const type = slotType(form, condition.left);
    return comparisonFits(condition.op, type)
        ? ''
        : `'${comparisons[condition.op].label}' does not fit ${valueTypes[type].phrase}`;
}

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
    if (comparisonProblem(form, condition) !== '') {
        condition.op = firstComparison(form, condition.left);
    }
    if (!comparisons[condition.op].right) {
        delete condition.right;
        return;
    }
    const expected = rightType(form, condition);
    if (!condition.right || slotProblem(form, on, condition.right, expected) !== '') {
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
    var: (form, action, field) => varOptions(form, field.type(form, action), '')[1]?.value ?? '',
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
        if (field.kind === 'slot' && fieldProblem(form, on, action, field) !== '') {
            action[field.key] = blankSlot(form, action, field);
        }
    }
}

const braces = /\{([^}]*)\}/g;

function textProblem(form, on, text) {
    for (const [, inner] of text.matchAll(braces)) {
        const name = inner.trim();
        if (!findValue(form, 'setting', name) && !findValue(form, 'var', name)) {
            const detail = Object.values(messageDetails).some((candidate) => candidate.name === name);
            if (!detail) {
                return `there is no game value '${name}'`;
            }
            if (on !== 'message') {
                return `'${name}' needs a player's message`;
            }
        }
    }
    return '';
}

const fieldProblems = {
    message: (form, on, action, field) => textProblem(form, on, action[field.key]),
    flag: () => '',
    var: (form, _on, action, field) => varProblem(form, action[field.key], field.type(form, action)),
    slot: (form, on, action, field) => slotProblem(form, on, action[field.key], field.type(form, action)),
};

export const fieldProblem = (form, on, action, field) => fieldProblems[field.kind](form, on, action, field);

const conditionProblems = (form, on, condition) => [
    slotProblem(form, on, condition.left, null),
    comparisonProblem(form, condition),
    condition.right ? slotProblem(form, on, condition.right, rightType(form, condition)) : '',
];

const allValues = (form) => [...form.settings, ...form.vars];

export function nameProblem(form, item) {
    const name = item.rejectedName ?? item.name;
    if (name === '') {
        return 'the name is empty';
    }
    if (/[{}]/.test(name)) {
        return 'the name contains a brace';
    }
    if (Object.values(messageDetails).some((detail) => detail.name === name)) {
        return 'the name is taken by a message detail';
    }
    return allValues(form).some((other) => other.id !== item.id && other.name === name) ? 'the name is used twice' : '';
}

/** Every problem the editor can find, each a sentence that starts with its place. */
export function gameProblems(form) {
    const problems = [];
    const add = (place, found) => {
        for (const problem of found.filter((text) => text !== '')) {
            problems.push(`${place}: ${problem}`);
        }
    };
    for (const [kind, { list, start }] of Object.entries(valueKinds)) {
        for (const item of form[list]) {
            add(`${kind} '${item.rejectedName ?? item.name}'`, [
                nameProblem(form, item),
                typedProblem(item[start], item.type),
            ]);
        }
    }
    for (const { on, rules } of form.triggers) {
        rules.forEach((rule, index) => {
            add(`${triggerLabels[on]}, rule ${index + 1}`, [
                ...rule.conditions.flatMap((condition) => conditionProblems(form, on, condition)),
                ...rule.actions.flatMap((action) =>
                    actionFields(on, action.type).map((field) => fieldProblem(form, on, action, field)),
                ),
            ]);
        });
    }
    return [...new Set(problems)];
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

export function renameValue(form, kind, item, to) {
    renameReads(form.triggers, kind, item.name, to);
    item.name = to;
}

/** Applies each typed name that is now allowed. A name that is not stays in `rejectedName`. */
function settleNames(form) {
    for (const [kind, { list }] of Object.entries(valueKinds)) {
        for (const item of form[list]) {
            if (item.rejectedName !== undefined && nameProblem(form, item) === '') {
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
    list.splice(
        list.findIndex((other) => other.id === item.id),
        1,
    );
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
    form[list].push(withId({ name, type, [start]: valueTypes[type].blank }));
}

export function retypeValue(kind, item, type) {
    const { start } = valueKinds[kind];
    item.type = type;
    if (typedProblem(item[start], type) !== '') {
        item[start] = valueTypes[type].blank;
    }
}
