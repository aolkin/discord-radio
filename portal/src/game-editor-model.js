export const typeKey = (type) => (typeof type === 'string' ? type : Object.keys(type)[0]);

export const isList = (type) => typeKey(type) === 'list';

/** The type of a list's items, or the type itself when it is not a list. */
const singleType = (type) => (isList(type) ? type.list : type);

const isNumeric = (type) => ['number', 'duration'].includes(typeKey(type));

const isTextual = (type) => ['text', 'choice', 'emoji'].includes(typeKey(type));

export const isGuildType = (type) => ['user', 'role', 'channel'].includes(typeKey(singleType(type)));

export const takesTyped = (type) => !isGuildType(type) && typeKey(singleType(type)) !== 'time';

// `input` names the input in the #game-value template that edits the type.
// `json` is what typeof gives for its values, and a type with `empty` also takes null.
export const valueTypes = {
    text: { label: 'text', plural: 'text', blank: '', input: 'text', json: 'string' },
    number: { label: 'number', plural: 'numbers', blank: 0, input: 'number', json: 'number' },
    duration: {
        label: 'duration (s)',
        plural: 'durations (s)',
        blank: 0,
        input: 'number',
        json: 'number',
        unit: 'seconds',
    },
    yes_no: {
        label: 'yes/no',
        plural: 'yes/no values',
        blank: false,
        input: 'yes_no',
        json: 'boolean',
    },
    choice: { label: 'choice', plural: 'choices', input: 'pick', json: 'string' },
    time: { label: 'time', plural: 'times', blank: null, json: 'string', empty: true },
    user: { label: 'user', plural: 'users', blank: null, json: 'string', empty: true },
    role: { label: 'role', plural: 'roles', blank: null, input: 'pick', json: 'string', empty: true },
    channel: {
        label: 'channel',
        plural: 'channels',
        blank: null,
        input: 'pick',
        json: 'string',
        empty: true,
    },
    emoji: {
        label: 'emoji',
        plural: 'emoji',
        blank: null,
        input: 'emoji',
        json: 'string',
        empty: true,
    },
    playlist: {
        label: 'playlist',
        plural: 'playlists',
        blank: null,
        input: 'pick',
        json: 'string',
        empty: true,
    },
    list: { input: 'list' },
};

const typeLabel = (type) =>
    isList(type) ? `list of ${valueTypes[typeKey(type.list)].plural}` : valueTypes[typeKey(type)].label;

export function blankValue(type) {
    if (isList(type)) {
        return [];
    }
    return typeKey(type) === 'choice' ? (type.choice[0] ?? '') : valueTypes[type].blank;
}

export const triggerLabels = {
    message: "player's message",
    activated: 'turned on',
    deactivated: 'turned off',
};

const messageDetails = {
    text: { name: 'message text', type: 'text' },
};

// `noStart` stands in for the starting value of a type that takes no typed value.
// `without` has the types that the kind cannot have.
export const valueKinds = {
    setting: {
        list: 'settings',
        start: 'default',
        startLabel: 'Default',
        noStart: 'filled in on placement',
        without: ['time', 'user'],
        label: 'Settings',
    },
    var: {
        list: 'vars',
        start: 'initial',
        startLabel: 'Initial value',
        noStart: 'starts empty',
        without: ['choice'],
        label: 'Vars',
    },
};

// `right` gives the type of the value to compare with from the left slot's own type,
// which is null when the left slot reads a game value that is gone.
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

// A slot field's `type` gives the type that the slot must have. A var field's `fits`
// says which types of var it takes.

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

export const blankGame = () => ({ name: '', settings: [], vars: [], triggers: [] });

export const blankRule = () => ({ join: 'all', conditions: [], actions: [] });

// A type that takes no typed value has no starting value.
const startOf = (type) => (takesTyped(type) ? blankValue(type) : null);

export function gameFromServer(name, game) {
    const values = (kind) => {
        const { list, start } = valueKinds[kind];
        return (game[list] ?? []).map((item) => ({ ...item, [start]: item[start] ?? startOf(item.type) }));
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

export function gameToServer({ settings, vars, triggers }) {
    const withoutEmpty = (item) =>
        Object.fromEntries(Object.entries(item).filter(([, value]) => value !== null || startOf(item.type) !== null));
    return { settings: settings.map(withoutEmpty), vars: vars.map(withoutEmpty), triggers };
}

const findValue = (form, kind, name) => form[valueKinds[kind].list].find((item) => item.name === name);

/** What the slot reads and its name. "now" has no name. */
const slotSource = (slot) => (typeof slot === 'string' ? [slot] : Object.entries(slot)[0]);

const isTyped = (slot) => slotSource(slot)[0] === 'value';

export const slotKey = (slot) => (isTyped(slot) ? 'value' : slotSource(slot).join(':'));

export function slotFromKey(key, expected) {
    if (key === 'value') {
        return { value: blankValue(expected ?? 'text') };
    }
    if (key === 'now') {
        return key;
    }
    const split = key.indexOf(':');
    return { [key.slice(0, split)]: key.slice(split + 1) };
}

const typeOfTyped = (value) => ({ number: 'number', boolean: 'yes_no' })[typeof value] ?? 'text';

/** The input for a typed value. It follows the value when the type is null, or is a list and the value is not. */
export function typedInput(value, type) {
    const followsValue = type === null || (isList(type) && !Array.isArray(value));
    return valueTypes[typeKey(followsValue ? typeOfTyped(value) : type)].input;
}

/** The slot's type, or null when it reads a game value that is gone. */
export function slotType(form, slot) {
    const [kind, name] = slotSource(slot);
    if (kind === 'value') {
        return typeOfTyped(name);
    }
    if (kind === 'now') {
        return 'time';
    }
    return (kind === 'message' ? messageDetails[name].type : findValue(form, kind, name)?.type) ?? null;
}

const sameType = (one, other) => JSON.stringify(one) === JSON.stringify(other);

// An `expected` type of null accepts every type.
const typeFits = (expected, type) =>
    expected === null ||
    sameType(type, expected) ||
    (isNumeric(type) && isNumeric(expected)) ||
    (isTextual(type) && isTextual(expected));

export const isCustomEmoji = (value) => /^<a?:\w+:\d+>$/.test(value ?? '');

export function typedFits(value, type) {
    if (type === null) {
        return true;
    }
    if (isList(type)) {
        return Array.isArray(value) && value.every((item) => item !== null && typedFits(item, type.list));
    }
    const { json, empty } = valueTypes[typeKey(type)];
    return (value === null && empty) || (typeof value === json && (type.choice?.includes(value) ?? true));
}

export function slotFits(form, on, slot, expected) {
    const [kind, name] = slotSource(slot);
    if (kind === 'value') {
        return (expected === null || takesTyped(expected)) && typedFits(name, expected);
    }
    const type = slotType(form, slot);
    return type !== null && typeFits(expected, type) && (kind !== 'message' || on === 'message');
}

const optionLabel = (name, type) => `${name} · ${typeLabel(type)}`;

const valueOptions = (form, kind, expected) =>
    form[valueKinds[kind].list]
        .filter((item) => typeFits(expected, item.type))
        .map((item) => ({ value: slotKey({ [kind]: item.name }), label: optionLabel(item.name, item.type) }));

export function slotGroups(form, on, expected) {
    const details = on === 'message' ? Object.entries(messageDetails) : [];
    const groups = [
        { label: 'Time', options: expected === 'time' ? [{ value: 'now', label: 'now' }] : [] },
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

/** The typed value the slot starts with, or the first pick that fits when it takes no typed value. */
function blankSlot(form, on, expected) {
    const pick = expected === null || takesTyped(expected) ? null : slotGroups(form, on, expected)[0]?.options[0];
    return slotFromKey(pick?.value ?? 'value', expected);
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

/** The type the right slot must have, or null for any type. */
export const rightType = (form, condition) => comparisons[condition.op].right(slotType(form, condition.left));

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
        condition.right = blankSlot(form, on, expected);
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
    // A slot's type can depend on the action's var.
    for (const field of [
        ...fields.filter(({ kind }) => kind === 'var'),
        ...fields.filter(({ kind }) => kind !== 'var'),
    ]) {
        action[field.key] = blankFields[field.kind](form, on, action, field);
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
                    fields.every((field) => field.kind !== 'var' || blankFields.var(form, on, {}, field) !== '')),
        )
        .map(([value, { label }]) => ({ value, label }));
}

/** Resets the slots that no longer fit the action's var. */
export function settleAction(form, on, action) {
    for (const field of actionFields(on, action.type)) {
        if (field.kind === 'slot' && !slotFits(form, on, action[field.key], field.type(form, action))) {
            action[field.key] = blankFields.slot(form, on, action, field);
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
    form[list].push({ name, type, [start]: blankValue(type) });
}

/** The types a setting or var can have, as the options of a picker. */
export function typeOptions(kind) {
    const keys = Object.keys(valueTypes).filter((key) => key !== 'list' && !valueKinds[kind].without.includes(key));
    return [
        { label: 'One value', options: keys.map((key) => ({ value: key, label: valueTypes[key].label })) },
        {
            label: 'List',
            options: keys.map((key) => ({ value: `list:${key}`, label: `list of ${valueTypes[key].plural}` })),
        },
    ];
}

export const typeOption = (type) => (isList(type) ? `list:${typeKey(type.list)}` : typeKey(type));

function typeFromOption(option) {
    const [first, item] = option.split(':');
    if (first === 'list') {
        return { list: typeFromOption(item) };
    }
    return first === 'choice' ? { choice: ['option 1'] } : first;
}

export function retypeValue(kind, item, option) {
    const { start } = valueKinds[kind];
    const type = typeFromOption(option);
    const value = item[start];
    const kept = value !== null && value !== '' && takesTyped(type) && typedFits(value, type);
    item.type = type;
    item[start] = kept ? value : startOf(type);
}

/** Replaces the options of a choice setting, and its default through `follow`. */
function changeOptions(setting, options, follow) {
    singleType(setting.type).choice = options;
    setting.default = isList(setting.type)
        ? setting.default.flatMap((item) => follow(item) ?? [])
        : follow(setting.default);
}

export const choiceOptions = (type) => singleType(type).choice ?? null;

export function addOption(setting) {
    const options = choiceOptions(setting.type);
    let count = options.length + 1;
    while (options.includes(`option ${count}`)) {
        count++;
    }
    changeOptions(setting, [...options, `option ${count}`], (item) => item);
}

export function renameOption(setting, index, text) {
    const options = choiceOptions(setting.type);
    // Two options can have the same text for a moment, and a value then belongs to the first.
    const follow = (item) => (options.indexOf(item) === index ? text.trim() : item);
    changeOptions(setting, options.with(index, text.trim()), follow);
}

export function removeOption(setting, index) {
    const options = choiceOptions(setting.type);
    const rest = options.toSpliced(index, 1);
    const fallback = isList(setting.type) ? null : (rest[0] ?? '');
    changeOptions(setting, rest, (item) => (item === options[index] ? fallback : item));
}
