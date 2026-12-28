import { commandTypes } from './bot-commands.js';
import gameCommands from './game-commands.json' with { type: 'json' };

export const typeKey = (type) => (typeof type === 'string' ? type : Object.keys(type)[0]);

export const isList = (type) => typeKey(type) === 'list';

export const singleType = (type) => (isList(type) ? type.list : type);

export const isNumeric = (type) => ['number', 'duration'].includes(typeKey(type));

const isTextual = (type) => ['text', 'choice', 'emoji'].includes(typeKey(type));

export const isGuildType = (type) => ['user', 'role', 'channel'].includes(typeKey(singleType(type)));

const isAnyList = (type) => typeKey(type) === 'list_of';

export const takesTyped = (type) => !isGuildType(type) && !isAnyList(type) && typeKey(singleType(type)) !== 'time';

export const typedAs = (expected) => (expected === 'text_or_list' ? 'text' : expected);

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

export const messageDetails = {
    text: { name: 'message text', type: 'text' },
    author: { name: 'message author', type: 'user' },
    mentions: { name: 'message mentions', type: { list: 'user' } },
    replies_to_bot: { name: 'replies to the bot', type: 'yes_no' },
};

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

export const namedKinds = {
    ...valueKinds,
    named: { list: 'named', start: 'formula', startLabel: 'Formula', label: 'Named values' },
};

const numbers = { result: 'number', wants: () => ['number', 'number'] };

export const operations = {
    count: { label: 'count of a list', parts: ['count of', 0], result: 'number', wants: () => [{ list_of: null }] },
    lower: {
        label: 'trimmed and lowercased',
        parts: [0, 'trimmed and lowercased'],
        result: 'text',
        wants: () => ['text'],
    },
    equals: {
        label: 'equals',
        parts: [0, 'equals', 1],
        result: 'yes_no',
        wants: ([left], typeOf) => [null, left ? typeOf(left) : null],
    },
    contains: {
        label: 'contains',
        parts: [0, 'contains', 1],
        result: 'yes_no',
        wants([left], typeOf) {
            const type = left ? typeOf(left) : null;
            return ['text_or_list', type && singleType(type)];
        },
    },
    plus: { label: 'plus', parts: [0, 'plus', 1], ...numbers },
    minus: { label: 'minus', parts: [0, 'minus', 1], ...numbers },
    times: { label: 'times', parts: [0, 'times', 1], ...numbers },
    divide: { label: 'divided by', parts: [0, 'divided by', 1], ...numbers },
    seconds_since: {
        label: 'seconds since',
        parts: ['seconds since', 0],
        result: 'number',
        wants: () => ['time'],
    },
    item: {
        label: 'item N of a list',
        parts: ['item', 0, 'of', 1],
        resultOf([, list], typeOf) {
            const type = typeOf(list);
            return type && isList(type) ? type.list : null;
        },
        wants: (_args, _typeOf, expected) => ['number', { list_of: expected === 'text_or_list' ? 'text' : expected }],
    },
    if: {
        label: 'if … then … else',
        parts: ['if', 0, 'then', 1, 'else', 2],
        resultOf: ([, yes], typeOf) => typeOf(yes),
        wants([, yes], typeOf, expected) {
            const isWide = expected === null || expected === 'text_or_list' || isAnyList(expected);
            return ['yes_no', expected, isWide ? yes && typeOf(yes) : expected];
        },
    },
};

export const formulaDepth = 3;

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
// says which types of var it takes. A field with a `blankLabel` can be left out, and
// the label says what happens then.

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
    return gameCommands[command].map((spec) => {
        const control = commandTypes[command].fields.find(({ key }) => key === spec.name);
        const { label, blankLabel = '(none)' } = control;
        return {
            key: spec.name,
            kind: 'slot',
            inFields: true,
            label,
            before: label,
            ...(spec.type === 'text' && { control }),
            braces: spec.braces,
            type: () => spec.type,
            ...(spec.required ? {} : { blankLabel }),
        };
    });
}

export const commandOptions = Object.keys(gameCommands).map((value) => ({ value, label: commandTypes[value].label }));

const emoji = { key: 'emoji', kind: 'slot', label: 'Emoji', type: () => 'emoji', blank: '👀' };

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
    deactivate: { label: 'Turn game off', fields: [] },
    if: {
        label: 'If',
        fields: [],
        start: (form, on) => ({ condition: blankCondition(form, on), actions: [] }),
    },
};

export const blankGame = () => ({ name: '', settings: [], vars: [], named: [], triggers: [] });

export const blankRule = () => ({ join: 'all', conditions: [], actions: [] });

// A type that takes no typed value has no starting value.
const startOf = (type) => (takesTyped(type) ? blankValue(type) : null);

const conditionFromServer = (condition) => ({ not: false, ...condition });

const actionsFromServer = {
    send: (action) => ({ reply: false, ...action }),
    command: (action) => ({ fields: {}, ...action }),
    if: ({ condition, actions = [], ...action }) => ({
        ...action,
        condition: conditionFromServer(condition),
        actions: actions.map(actionFromServer),
    }),
};

function actionFromServer(action) {
    return actionsFromServer[action.type]?.(action) ?? { ...action };
}

export function gameFromServer(name, game) {
    const values = (kind) => {
        const { list, start } = valueKinds[kind];
        return (game[list] ?? []).map((item) => ({ ...item, [start]: item[start] ?? startOf(item.type) }));
    };
    const rule = ({ join = 'all', conditions = [], actions = [] }) => ({
        join,
        conditions: conditions.map(conditionFromServer),
        actions: actions.map(actionFromServer),
    });
    return {
        name,
        settings: values('setting'),
        vars: values('var'),
        named: game.named ?? [],
        triggers: (game.triggers ?? []).map(({ on, rules = [] }) => ({ on, rules: rules.map(rule) })),
    };
}

export function gameToServer({ settings, vars, named, triggers }) {
    const withoutEmpty = (item) =>
        Object.fromEntries(Object.entries(item).filter(([, value]) => value !== null || startOf(item.type) !== null));
    return { settings: settings.map(withoutEmpty), vars: vars.map(withoutEmpty), named, triggers };
}

const findValue = (form, kind, name) => form[namedKinds[kind].list].find((item) => item.name === name);

/** What the slot reads and its name. "now" has no name, and neither does an optional slot that is left out. */
const slotSource = (slot = 'none') => (typeof slot === 'string' ? [slot] : Object.entries(slot)[0]);

export const slotKey = (slot) => {
    const [kind, name] = slotSource(slot);
    return ['value', 'formula'].includes(kind) || name === undefined ? kind : `${kind}:${name}`;
};

export const typedOptions = (expected) =>
    expected === null
        ? ['text', 'number', 'yes_no'].map((type) => ({
              value: `value:${type}`,
              label: `typed ${valueTypes[type].label}…`,
          }))
        : [{ value: 'value', label: 'typed value…' }];

export const typedOption = (slot, expected) => (expected === null ? `value:${typeOfTyped(slot.value)}` : 'value');

export function slotFromKey(key, expected) {
    if (key === 'value') {
        const type = typedAs(expected) ?? 'text';
        return { value: isAnyList(type) ? null : blankValue(type) };
    }
    if (key.startsWith('value:')) {
        return { value: blankValue(key.slice('value:'.length)) };
    }
    if (key === 'now') {
        return key;
    }
    const split = key.indexOf(':');
    return { [key.slice(0, split)]: key.slice(split + 1) };
}

export function slotName(slot) {
    const [kind, name] = slotSource(slot);
    return kind === 'message' ? messageDetails[name].name : (name ?? kind);
}

// Alpine reads an emptied number input as null.
const typeOfTyped = (value) =>
    value === null ? 'number' : ({ number: 'number', boolean: 'yes_no' }[typeof value] ?? 'text');

export function typedInput(value, type) {
    const followsValue = type === null || (isList(type) && !Array.isArray(value));
    return valueTypes[typeKey(followsValue ? typeOfTyped(value) : type)].input;
}

export function slotType(form, slot, inside = []) {
    const [kind, name] = slotSource(slot);
    const typeOf = (arg) => slotType(form, arg, inside);
    if (kind === 'value') {
        return typeOfTyped(name);
    }
    if (kind === 'now') {
        return 'time';
    }
    if (kind === 'formula') {
        const { result, resultOf } = operations[name.op];
        return result ?? resultOf(name.args, typeOf);
    }
    if (kind === 'named') {
        const item = inside.includes(name) ? undefined : findValue(form, kind, name);
        return item ? slotType(form, item.formula, [...inside, name]) : null;
    }
    return (kind === 'message' ? messageDetails[name].type : findValue(form, kind, name)?.type) ?? null;
}

export const argTypes = (form, { op, args }, expected) =>
    operations[op].wants(args, (slot) => slotType(form, slot), expected);

export function slotReads(form, slot, found = new Map()) {
    const [kind, name] = slotSource(slot);
    if (kind === 'formula') {
        for (const arg of name.args) {
            slotReads(form, arg, found);
        }
    } else if (kind !== 'value' && !found.has(slotKey(slot))) {
        found.set(slotKey(slot), kind);
        const item = kind === 'named' && findValue(form, kind, name);
        if (item) {
            slotReads(form, item.formula, found);
        }
    }
    return found;
}

const readsMessage = (form, slot) => [...slotReads(form, slot).values()].includes('message');

const readsNamed = (form, slot, name) => slotReads(form, slot).has(slotKey({ named: name }));

const sameType = (one, other) => JSON.stringify(one) === JSON.stringify(other);

const typeFits = (expected, type) =>
    expected === null ||
    (expected === 'text_or_list' && (type === 'text' || isList(type))) ||
    (isAnyList(expected) && isList(type) && typeFits(expected.list_of, type.list)) ||
    sameType(type, expected) ||
    (isNumeric(type) && isNumeric(expected)) ||
    (isTextual(type) && isTextual(expected));

export const isCustomEmoji = (value) => /^<a?:\w+:\d+>$/.test(value ?? '');

export function typedFits(value, type) {
    if (type === null) {
        return value !== null && !Array.isArray(value);
    }
    if (isList(type)) {
        return Array.isArray(value) && value.every((item) => item !== null && typedFits(item, type.list));
    }
    const { json, empty } = valueTypes[typeKey(type)];
    return (value === null && empty) || (typeof value === json && (type.choice?.includes(value) ?? true));
}

export function slotFits(form, on, slot, expected) {
    const [kind, value] = slotSource(slot);
    if (kind === 'value') {
        return (expected === null || takesTyped(expected)) && typedFits(value, typedAs(expected));
    }
    const type = slotType(form, slot);
    if (kind === 'formula') {
        return type === null || value.op === 'if' || typeFits(expected, type);
    }
    return type !== null && typeFits(expected, type) && (on === 'message' || !readsMessage(form, slot));
}

export const optionLabel = (name, type) => `${name} · ${typeLabel(type)}`;

const valueOptions = (form, kind, expected) =>
    form[valueKinds[kind].list]
        .filter((item) => typeFits(expected, item.type))
        .map((item) => ({ value: slotKey({ [kind]: item.name }), label: optionLabel(item.name, item.type) }));

const namedOptions = (form, on, expected, inside) =>
    form.named
        .map(({ name }) => ({ name, slot: { named: name } }))
        .filter(({ slot }) => slotFits(form, on, slot, expected) && !(inside && readsNamed(form, slot, inside.name)))
        .map(({ name, slot }) => ({ value: slotKey(slot), label: optionLabel(name, slotType(form, slot)) }));

export function slotGroups(form, on, expected, inside) {
    const details = on === 'message' ? Object.entries(messageDetails) : [];
    const groups = [
        { label: 'Time', options: expected === 'time' ? [{ value: 'now', label: 'now' }] : [] },
        ...Object.entries(valueKinds).map(([kind, { label }]) => ({
            label,
            options: valueOptions(form, kind, expected),
        })),
        { label: namedKinds.named.label, options: namedOptions(form, on, expected, inside) },
        {
            label: 'Message',
            options: details
                .filter(([, detail]) => typeFits(expected, detail.type))
                .map(([key, { name, type }]) => ({ value: slotKey({ message: key }), label: optionLabel(name, type) })),
        },
    ];
    return groups.filter((group) => group.options.length > 0);
}

export function blankSlot(form, on, expected, passed = []) {
    if (expected === null || takesTyped(expected)) {
        return slotFromKey('value', expected);
    }
    const options = slotGroups(form, on, expected).flatMap((group) => group.options);
    const picks = options.filter(({ value }) => !value.startsWith('named:'));
    const pick = picks.find(({ value }) => !passed.includes(value)) ?? picks[0];
    return slotFromKey(pick?.value ?? 'value', expected);
}

export function settleFormula(form, on, formula, expected) {
    formula.args.forEach((arg, index) => {
        const type = argTypes(form, formula, expected)[index];
        if (!slotFits(form, on, arg, type)) {
            formula.args[index] = blankSlot(form, on, type);
        }
    });
}

export function blankFormula(form, on, expected, op, kept = []) {
    const formula = { op, args: [] };
    const count = operations[op].parts.filter((part) => typeof part === 'number').length;
    for (let index = 0; index < count; index++) {
        const type = argTypes(form, formula, expected)[index] ?? null;
        const slot = kept[index];
        formula.args.push(slot && slotFits(form, on, slot, type) ? slot : blankSlot(form, on, type, ['now']));
    }
    return formula;
}

export const operationOptions = (expected, current) =>
    Object.entries(operations)
        .filter(
            ([op, { result }]) =>
                op === current ||
                (result
                    ? typeFits(expected, result)
                    : op === 'if' || expected === null || !(isList(expected) || isAnyList(expected))),
        )
        .map(([value, { label }]) => ({ value, label }));

export function firstFormula(form, on, expected) {
    const formulas = operationOptions(expected).map(({ value }) => blankFormula(form, on, expected, value));
    const isFilledIn = (formula) =>
        argTypes(form, formula, expected).every((type, index) => slotFits(form, on, formula.args[index], type));
    return { formula: formulas.find(isFilledIn) ?? formulas[0] };
}

export function canBeNamed(form, slot, expected) {
    const type = slotType(form, slot);
    return type !== null && typeFits(expected, type);
}

/** Moves the formula of the slot `owner[key]` into a new named value, which the slot then reads. */
export function saveAsNamed(form, owner, key, name) {
    form.named.push({ name, formula: owner[key] });
    owner[key] = { named: name };
}

export function mentionedNamed(form, text) {
    const names = [...text.matchAll(inBraces)].map(([, inner]) => inner.trim());
    return form.named.filter(({ name }) => names.includes(name));
}

const inBraces = /\{([^}]*)\}/g;

/** Where the action keeps text with braces, each as [owner, key]. */
function textsWithBraces(node) {
    if (node.type === 'send') {
        return [[node, 'text']];
    }
    if (node.type !== 'command') {
        return [];
    }
    return gameCommands[node.command]
        .filter(({ name, braces }) => braces && typeof node.fields[name]?.value === 'string')
        .map(({ name }) => [node.fields[name], 'value']);
}

/** The named values that no rule reads, not even through another named value. */
export function unusedNamed(form) {
    const found = new Map();
    const visit = (node) => {
        for (const [owner, key] of textsWithBraces(node)) {
            for (const [, inner] of owner[key].matchAll(inBraces)) {
                slotReads(form, { named: inner.trim() }, found);
            }
        }
        for (const [key, child] of Object.entries(node)) {
            if (key === 'named') {
                slotReads(form, { named: child }, found);
            } else if (child !== null && typeof child === 'object') {
                visit(child);
            }
        }
    };
    visit(form.triggers);
    return form.named.filter(({ name }) => !found.has(slotKey({ named: name })));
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

export function actionFields(on, action) {
    const { fields, moreFields } = actionTypes[action.type];
    return [...fields, ...(moreFields?.(action) ?? [])].filter((field) => !field.needsMessage || on === 'message');
}

/** The object that holds the field's value. */
export const fieldOwner = (action, field) => (field.inFields ? action.fields : action);

/** How many "if" actions can be inside each other. */
const maxIfs = 2;

const blankFields = {
    message: () => '',
    flag: () => false,
    var: (form, _on, _action, field) => varOptions(form, field)[0]?.value ?? '',
    slot: (form, on, action, field) =>
        field.blank === undefined ? blankSlot(form, on, field.type(form, action)) : { value: field.blank },
};

/** A new action. `start` has values to use in place of its usual ones. */
export function blankAction(form, on, type, start) {
    const action = { type, ...(start ?? actionTypes[type].start?.(form, on)) };
    const fields = actionFields(on, action).filter(
        ({ kind, blankLabel }) => kind !== 'command' && blankLabel === undefined,
    );
    // A slot's type can depend on the action's var.
    for (const field of [
        ...fields.filter(({ kind }) => kind === 'var'),
        ...fields.filter(({ kind }) => kind !== 'var'),
    ]) {
        fieldOwner(action, field)[field.key] = blankFields[field.kind](form, on, action, field);
    }
    return action;
}

/**
 * Actions that can run under the trigger and have a var to change or a value to compare, if they
 * need one. `ifs` counts the "if" actions around it.
 */
export function actionOptions(form, on, current, ifs = 0) {
    const canBeIf = ifs < maxIfs && blankCondition(form, on) !== null;
    return Object.entries(actionTypes)
        .filter(
            ([type, { needsMessage, fields }]) =>
                type === current ||
                ((type !== 'if' || canBeIf) &&
                    (!needsMessage || on === 'message') &&
                    fields.every((field) => field.kind !== 'var' || blankFields.var(form, on, {}, field) !== '')),
        )
        .map(([value, { label }]) => ({ value, label }));
}

/** Resets the slots that no longer fit the action's var. */
export function settleAction(form, on, action) {
    for (const field of actionFields(on, action)) {
        if (field.kind === 'slot' && !slotFits(form, on, action[field.key], field.type(form, action))) {
            action[field.key] = blankFields.slot(form, on, action, field);
        }
    }
}

const allValues = (form) => [...form.settings, ...form.vars, ...form.named];

export function nameAllowed(form, name, item) {
    const others = [...Object.values(messageDetails), ...allValues(form).filter((other) => other !== item)];
    return name !== '' && !/[{}]/.test(name) && !others.some((other) => other.name === name);
}

function renameReads(node, kind, from, to) {
    for (const [owner, key] of textsWithBraces(node)) {
        owner[key] = owner[key].replace(inBraces, (whole, inner) => (inner.trim() === from ? `{${to}}` : whole));
    }
    for (const [key, child] of Object.entries(node)) {
        if (key === kind && child === from) {
            node[key] = to;
        } else if (child !== null && typeof child === 'object') {
            renameReads(child, kind, from, to);
        }
    }
}

function renameValue(form, kind, item, to) {
    renameReads(form.triggers, kind, item.name, to);
    renameReads(form.named, kind, item.name, to);
    item.name = to;
}

export const rejectedNames = (form) => allValues(form).filter((item) => item.rejectedName !== undefined);

/** Applies each typed name that is now allowed. A name that is not stays in `rejectedName`. */
function settleNames(form) {
    for (const [kind, { list }] of Object.entries(namedKinds)) {
        for (const item of form[list]) {
            if (item.rejectedName !== undefined && nameAllowed(form, item.rejectedName, item)) {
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
    const list = form[namedKinds[kind].list];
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
    const follow = (item) => (options.indexOf(item) === index ? text.trim() : item);
    changeOptions(setting, options.with(index, text.trim()), follow);
}

export function removeOption(setting, index) {
    const options = choiceOptions(setting.type);
    const rest = options.toSpliced(index, 1);
    const fallback = isList(setting.type) ? null : (rest[0] ?? '');
    changeOptions(setting, rest, (item) => (item === options[index] ? fallback : item));
}
