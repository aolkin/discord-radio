import { commandTypes } from './bot-commands.js';
import gameCommands from './game-commands.json' with { type: 'json' };

export const typeKey = (type) => (typeof type === 'string' ? type : Object.keys(type)[0]);

export const isList = (type) => typeKey(type) === 'list';

/** The type of a list's items, or the type itself when it is not a list. */
const singleType = (type) => (isList(type) ? type.list : type);

const isNumeric = (type) => ['number', 'duration'].includes(typeKey(type));

const isTextual = (type) => ['text', 'choice', 'emoji'].includes(typeKey(type));

export const isGuildType = (type) => ['user', 'role', 'channel'].includes(typeKey(singleType(type)));

// A slot can also ask for more than one type: { list_of: type } takes a list whose items fit
// the type, or any list when the type is null, and 'text_or_list' takes text or a list.
const isAnyList = (type) => typeKey(type) === 'list_of';

export const takesTyped = (type) => !isGuildType(type) && !isAnyList(type) && typeKey(singleType(type)) !== 'time';

/** The type of a typed value in a slot that asks for `expected`. */
export const typedAs = (expected) => (expected === 'text_or_list' ? 'text' : expected);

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
    timer: 'timer finishes',
    settings_changed: 'settings change',
};

/** The trigger in words. The bot's messages name triggers in the same way. */
export const triggerLabel = ({ on, timer }) => (on === 'timer' ? `timer '${timer}' finishes` : triggerLabels[on]);

// The triggers that have details, with the picker's label for them.
const detailLabels = { message: 'Message', settings_changed: 'Settings change' };

const messageDetails = {
    text: { name: 'message text', on: 'message', type: 'text' },
    author: { name: 'message author', on: 'message', type: 'user' },
    mentions: { name: 'message mentions', on: 'message', type: { list: 'user' } },
    replies_to_bot: { name: 'replies to the bot', on: 'message', type: 'yes_no' },
    changed_setting: { name: 'changed setting', on: 'settings_changed' },
};

const changedSetting = { message: 'changed_setting' };

/** The changed setting is one of the setting names, so what it is compared with is picked from them. */
const detailType = (form, name) => messageDetails[name].type ?? { choice: form.settings.map((item) => item.name) };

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

/** Everything that has a name and a value, and where the form keeps it. */
export const namedKinds = {
    ...valueKinds,
    named: { list: 'named', start: 'formula', startLabel: 'Formula', label: 'Named values' },
};

const numbers = { result: 'number', wants: () => ['number', 'number'] };

// `parts` are the words and the slots, by index, in reading order. `result` is the formula's
// type, or is left out when `resultOf` finds it from the slots. `wants` gives the type each
// slot must have. Both can use `typeOf`, which gives a slot's own type.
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

/** How deep the editor offers to nest formulas. */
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

// A slot field's `type` gives the type that the slot must have. A var field's `fits`
// says which types of var it takes. A field with a `blankLabel` can be left out, and
// the label says what happens then. `start` gives the slot that a new action has under
// a trigger, for a field that does not start with the first that fits.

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
        start: (on) => (on === 'message' ? { message: 'author' } : undefined),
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
        fields: [timerField, { ...seconds('seconds', 'Seconds', 'for'), after: 's' }],
    },
    cancel_timer: { label: 'Cancel timer', fields: [timerField] },
    deactivate: { label: 'Turn game off', fields: [] },
    script: { label: 'Script', fields: [] },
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

/** Whether the condition or action is a script. A scripted condition has no "not". */
export const isScripted = (row) => 'script' in row || row.type === 'script';

const conditionFromServer = (condition) => (isScripted(condition) ? { ...condition } : { not: false, ...condition });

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
        triggers: (game.triggers ?? []).map(({ rules = [], ...trigger }) => ({ ...trigger, rules: rules.map(rule) })),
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
    return ['value', 'formula', 'script'].includes(kind) || name === undefined ? kind : `${kind}:${name}`;
};

/** The typed values to pick from. A slot of any type offers one per kind of value that shows its own type. */
export const typedOptions = (expected) =>
    expected === null
        ? ['text', 'number', 'yes_no'].map((type) => ({
              value: `value:${type}`,
              label: `typed ${valueTypes[type].label}…`,
          }))
        : [{ value: 'value', label: 'typed value…' }];

/** The option of `typedOptions` that the slot has. */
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
    if (kind === 'message') {
        return messageDetails[name].name;
    }
    return typeof name === 'string' ? name : kind;
}

// Alpine reads an emptied number input as null.
const typeOfTyped = (value) =>
    value === null ? 'number' : ({ number: 'number', boolean: 'yes_no' }[typeof value] ?? 'text');

/** The input for a typed value. It follows the value when the type is null, or is a list and the value is not. */
export function typedInput(value, type) {
    const followsValue = type === null || (isList(type) && !Array.isArray(value));
    return valueTypes[typeKey(followsValue ? typeOfTyped(value) : type)].input;
}

/**
 * The slot's type, or null when it reads a game value that is gone or a named value that
 * reads itself. `inside` holds the names of the named values on the way to the slot.
 */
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
    if (kind === 'script') {
        return name.returns;
    }
    if (kind === 'named') {
        const item = inside.includes(name) ? undefined : findValue(form, kind, name);
        return item ? slotType(form, item.formula, [...inside, name]) : null;
    }
    return kind === 'message' ? detailType(form, name) : (findValue(form, kind, name)?.type ?? null);
}

/** The type each slot of the formula must have, or null for any type. */
export const argTypes = (form, { op, args }, expected) =>
    operations[op].wants(args, (slot) => slotType(form, slot), expected);

// A quoted name in a script. The name is all there is between the brackets or before the comma.
// A match has what comes before the name and the name as it is written.
const quotedAfter = (before) => new RegExp(`(${before}\\s*")((?:[^"\\\\]|\\\\.)*)(?="\\s*[\\],)])`, 'g');

const readsInScript = {
    setting: [quotedAfter('\\bsettings\\[')],
    var: [quotedAfter('\\bvars\\['), quotedAfter('(?<!\\.)\\b(?:set|increase|add|remove|reset)\\(')],
    named: [quotedAfter('\\bnamed\\[')],
};

const timersInScript = quotedAfter('\\b(?:start|cancel)_timer\\(');

const startsInScript = quotedAfter('\\bstart_timer\\(');

const quoted = (name) => JSON.stringify(name).slice(1, -1);

const renameInScript = (code, pattern, from, to) =>
    code.replace(pattern, (whole, before, name) => (name === quoted(from) ? before + quoted(to) : whole));

// What each row and formula had before its last switch between pickers and script. It is not
// part of the form, so it lasts only while the editor is open.
const putAside = new WeakMap();

/** Every object inside the node, with what its switches put aside. */
const nodesIn = (node) =>
    node === null || typeof node !== 'object'
        ? []
        : [node, ...Object.values(node).flatMap(nodesIn), ...nodesIn(putAside.get(node) ?? null)];

/** Where the condition, slot or action itself keeps a script's code, as [owner, key]. */
const scriptsOf = (node) => ['script', 'code'].filter((key) => typeof node[key] === 'string').map((key) => [node, key]);

/** Every place inside the node that keeps a script's code. */
const scriptsIn = (node) =>
    node === null || typeof node !== 'object' ? [] : [...scriptsOf(node), ...Object.values(node).flatMap(scriptsIn)];

// A script can also read `named.board`, or keep the name in a variable first, so every mention counts.
const mentionsNamed = (code, name) =>
    /\bnamed\b/.test(code) &&
    (code.includes(`"${quoted(name)}"`) ||
        code.includes(`\`${name}\``) ||
        [...code.matchAll(/\bnamed\s*\??\.\s*(\w+)/g)].some(([, property]) => property === name));

function scriptReads(form, code, found) {
    for (const item of form.named) {
        if (mentionsNamed(code, item.name)) {
            slotReads(form, { named: item.name }, found);
        }
    }
}

/**
 * The kind and name of every game value or message detail that the slot reads, through named
 * values too. A script adds only the named values it mentions.
 */
function slotReads(form, slot, found = new Map()) {
    const [kind, name] = slotSource(slot);
    if (kind === 'formula') {
        for (const arg of name.args) {
            slotReads(form, arg, found);
        }
    } else if (kind === 'script') {
        scriptReads(form, name.code, found);
    } else if (kind !== 'value' && !found.has(slotKey(slot))) {
        found.set(slotKey(slot), [kind, name]);
        const item = kind === 'named' && findValue(form, kind, name);
        if (item) {
            slotReads(form, item.formula, found);
        }
    }
    return found;
}

/** Whether the trigger has every detail that the slot reads. */
const hasDetails = (form, on, slot) =>
    [...slotReads(form, slot).values()].every(([kind, name]) => kind !== 'message' || messageDetails[name].on === on);

const readsNamed = (form, slot, name) => slotReads(form, slot).has(slotKey({ named: name }));

const sameType = (one, other) => JSON.stringify(one) === JSON.stringify(other);

// An `expected` type of null accepts every type.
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
    return type !== null && typeFits(expected, type) && hasDetails(form, on, slot);
}

const optionLabel = (name, type) => `${name} · ${typeLabel(type)}`;

const valueOptions = (form, kind, expected) =>
    form[valueKinds[kind].list]
        .filter((item) => typeFits(expected, item.type))
        .map((item) => ({ value: slotKey({ [kind]: item.name }), label: optionLabel(item.name, item.type) }));

const namedOptions = (form, on, expected, inside) =>
    form.named
        .map(({ name }) => ({ name, slot: { named: name } }))
        .filter(({ slot }) => slotFits(form, on, slot, expected) && !(inside && readsNamed(form, slot, inside.name)))
        .map(({ name, slot }) => ({ value: slotKey(slot), label: optionLabel(name, slotType(form, slot)) }));

/** The picker's options that fit. `inside` is the named value whose formula the slot is in, which it cannot read. */
export function slotGroups(form, on, expected, inside) {
    const details = Object.keys(messageDetails).filter((name) => messageDetails[name].on === on);
    const groups = [
        { label: 'Time', options: expected === 'time' ? [{ value: 'now', label: 'now' }] : [] },
        ...Object.entries(valueKinds).map(([kind, { label }]) => ({
            label,
            options: valueOptions(form, kind, expected),
        })),
        { label: namedKinds.named.label, options: namedOptions(form, on, expected, inside) },
        {
            label: detailLabels[on],
            options: details
                .map((key) => ({ slot: { message: key }, type: detailType(form, key) }))
                .filter(({ type }) => typeFits(expected, type))
                .map(({ slot, type }) => ({ value: slotKey(slot), label: optionLabel(slotName(slot), type) })),
        },
    ];
    return groups.filter((group) => group.options.length > 0);
}

/**
 * The typed value the slot starts with, or the first pick that fits when it takes no typed
 * value. It takes a pick from `passed` only when there is no other.
 */
function blankSlot(form, on, expected, passed = []) {
    if (expected === null || takesTyped(expected)) {
        return slotFromKey('value', expected);
    }
    const options = slotGroups(form, on, expected).flatMap((group) => group.options);
    // A named value here could be the one whose formula the slot is in.
    const picks = options.filter(({ value }) => !value.startsWith('named:'));
    const pick = picks.find(({ value }) => !passed.includes(value)) ?? picks[0];
    return slotFromKey(pick?.value ?? 'value', expected);
}

/** Resets the slots of the formula that no longer fit. */
export function settleFormula(form, on, formula, expected) {
    formula.args.forEach((arg, index) => {
        const type = argTypes(form, formula, expected)[index];
        if (!slotFits(form, on, arg, type)) {
            formula.args[index] = blankSlot(form, on, type);
        }
    });
}

/** A formula with the operation, which keeps the slots from `kept` that fit. */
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

/** The operations whose result can fit the slot, plus its current one. */
export const operationOptions = (expected, current) =>
    Object.entries(operations)
        .filter(
            ([op, { result }]) =>
                op === current || (result ? typeFits(expected, result) : op === 'if' || !wantsList(expected)),
        )
        .map(([value, { label }]) => ({ value, label }));

const wantsList = (type) => type !== null && (isList(type) || isAnyList(type));

/** The formula a slot starts with: the first that fits and has every value it needs. */
export function firstFormula(form, on, expected) {
    const formulas = operationOptions(expected).map(({ value }) => blankFormula(form, on, expected, value));
    const isFilledIn = (formula) =>
        argTypes(form, formula, expected).every((type, index) => slotFits(form, on, formula.args[index], type));
    return { formula: formulas.find(isFilledIn) ?? formulas[0] };
}

/** The result types that a script in the slot can have, plus its current one, as the options of a picker. */
export const resultOptions = (expected, current) =>
    typeOptions('var')
        .map(({ label, options }) => ({
            label,
            options: options.filter(
                ({ value }) => typeFits(expected, typeFromOption(value)) || (current && value === typeOption(current)),
            ),
        }))
        .filter(({ options }) => options.length > 0);

export function setResultType({ script }, option) {
    script.returns = typeFromOption(option);
}

/** Whether the slot's formula would still fit the slot as a named value. */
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
        for (const [owner, key] of scriptsOf(node)) {
            scriptReads(form, owner[key], found);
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
    const value = condition.right?.value;
    const carried = { value: Array.isArray(value) ? value[0] : [value] };
    condition.right =
        [condition.right, carried].find((slot) => slot && slotFits(form, on, slot, expected)) ??
        blankSlot(form, on, expected);
}

/** A new condition on the first value the rule can read, or null when there is none. */
export function blankCondition(form, on) {
    const first = slotGroups(form, on, null)[0]?.options[0];
    const usual = { message: { message: 'text' }, settings_changed: changedSetting }[on];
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

/** The object that holds the field's value. */
export const fieldOwner = (action, field) => (field.inFields ? action.fields : action);

/** How many "if" actions can be inside each other. */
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
                (type !== 'script' &&
                    (type !== 'if' || canBeIf) &&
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

const sampleScripts = {
    condition: 'message.text.to_lower().contains(settings["message"].to_lower())',
    action: 'vars["guessed"].push(named["guess"]);\nsend(named["board"]);',
    formula: 'vars["guessed"].len()',
};

/** Puts `owner[key]` aside, for what the last switch put aside or else what `start` gives. */
function switchOver(owner, key, start) {
    const current = owner[key];
    owner[key] = putAside.get(current) ?? start();
    putAside.delete(current);
    // Reads the new row back, because a reactive owner gives out its own version of it.
    putAside.set(owner[key], current);
}

/** Whether the condition has pickers to switch to. Without a value to compare there are none. */
export const hasPickers = (form, on, condition) => putAside.has(condition) || blankCondition(form, on) !== null;

export const switchCondition = (form, on, owner, key) =>
    switchOver(owner, key, () =>
        isScripted(owner[key]) ? blankCondition(form, on) : { script: sampleScripts.condition },
    );

export const switchAction = (form, on, actions, index) =>
    switchOver(actions, index, () =>
        isScripted(actions[index]) ? blankAction(form, on, 'send') : { type: 'script', code: sampleScripts.action },
    );

export const switchFormula = (form, on, owner, key, expected) =>
    switchOver(owner, key, () => {
        if (isScripted(owner[key])) {
            return firstFormula(form, on, expected);
        }
        const types = resultOptions(expected).flatMap(({ options }) => options.map(({ value }) => value));
        const returns = types.includes('number') ? 'number' : typeFromOption(types[0] ?? 'text');
        return { script: { code: sampleScripts.formula, returns } };
    });

const allValues = (form) => [...form.settings, ...form.vars, ...form.named];

export function nameAllowed(form, name, item) {
    const others = [...Object.values(messageDetails), ...allValues(form).filter((other) => other !== item)];
    return name !== '' && !/[{}]/.test(name) && !others.some((other) => other.name === name);
}

const allActions = (actions) => actions.flatMap((action) => [action, ...allActions(action.actions ?? [])]);

const timerActions = (form) =>
    form.triggers
        .flatMap(({ rules }) => rules.flatMap(({ actions }) => allActions(actions)))
        .filter(({ type }) => type === 'start_timer' || type === 'cancel_timer');

const timerTriggers = (form) => form.triggers.filter(({ on }) => on === 'timer');

const startedTimers = (form) => {
    const names = timerActions(form)
        .filter(({ type }) => type === 'start_timer')
        .map((action) => action.timer);
    const written = scriptsIn(form.triggers).flatMap(([owner, key]) => [...owner[key].matchAll(startsInScript)]);
    return [...names, ...written.map(([, , name]) => name)];
};

/** Every timer name in the game, those of its triggers first. */
export const timerNames = (form) => [
    ...new Set([...timerTriggers(form), ...timerActions(form)].map((node) => node.timer).filter((name) => name !== '')),
];

/** A note on an action that starts a timer whose finish runs nothing. It does not stop a save. */
export const startHint = (form, action) =>
    action.type === 'start_timer' &&
    action.timer !== '' &&
    !timerTriggers(form).some((trigger) => trigger.timer === action.timer)
        ? 'no trigger runs when this timer finishes'
        : '';

/** A note on a trigger whose timer never starts. It does not stop a save. */
export const triggerHint = (form, trigger) =>
    trigger.on === 'timer' && trigger.rejectedName === undefined && !startedTimers(form).includes(trigger.timer)
        ? 'no rule starts this timer'
        : '';

/** Applies each typed timer name that is now allowed to its trigger and to every action that uses the timer. */
function settleTimers(form) {
    for (const trigger of timerTriggers(form)) {
        const { timer: from, rejectedName: to } = trigger;
        if (to && !timerTriggers(form).some((other) => other !== trigger && other.timer === to)) {
            for (const node of nodesIn(form.triggers)) {
                if (node.timer === from) {
                    node.timer = to;
                }
                for (const [owner, key] of scriptsOf(node)) {
                    owner[key] = renameInScript(owner[key], timersInScript, from, to);
                }
            }
            delete trigger.rejectedName;
        }
    }
}

export function typeTimer(form, trigger, text) {
    trigger.rejectedName = text.trim();
    settleTimers(form);
}

/** Adds the trigger. A timer trigger gets a timer that starts but has no trigger yet, or a new one. */
export function addTrigger(form, on) {
    if (on !== 'timer') {
        form.triggers.push({ on, rules: [] });
        return;
    }
    const taken = timerTriggers(form).flatMap(({ timer, rejectedName }) => [timer, rejectedName]);
    const waiting = startedTimers(form).find((name) => name !== '' && !taken.includes(name));
    form.triggers.push({ on, timer: waiting ?? freeName('timer', taken), rules: [] });
}

export function removeTrigger(form, trigger) {
    form.triggers.splice(form.triggers.indexOf(trigger), 1);
    settleTimers(form);
}

function freeName(base, taken) {
    let name = base;
    for (let count = 2; taken.includes(name); count++) {
        name = `${base} ${count}`;
    }
    return name;
}

/** The slots that a condition or an "equals" formula compares and that can hold setting names. */
function comparedSlots(node) {
    if (node.op !== 'equals' && node.op !== 'is_one_of') {
        return [];
    }
    return node.args ?? [node.left, node.right];
}

function renameReads(node, kind, from, to) {
    const compared = comparedSlots(node);
    if (kind === 'setting' && compared.some((slot) => slotKey(slot) === slotKey(changedSetting))) {
        const renamed = (value) => (value === from ? to : value);
        for (const slot of compared.filter((other) => other?.value !== undefined)) {
            slot.value = Array.isArray(slot.value) ? slot.value.map(renamed) : renamed(slot.value);
        }
    }
    for (const [owner, key] of textsWithBraces(node)) {
        owner[key] = owner[key].replace(inBraces, (whole, inner) => (inner.trim() === from ? `{${to}}` : whole));
    }
    for (const [owner, key] of scriptsOf(node)) {
        for (const pattern of readsInScript[kind]) {
            owner[key] = renameInScript(owner[key], pattern, from, to);
        }
    }
    if (node[kind] === from) {
        node[kind] = to;
    }
}

function renameValue(form, kind, item, to) {
    for (const node of nodesIn([form.triggers, form.named])) {
        renameReads(node, kind, item.name, to);
    }
    item.name = to;
}

export const rejectedNames = (form) =>
    [...allValues(form), ...form.triggers].filter((item) => item.rejectedName !== undefined);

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
    const name = freeName(`new ${kind}`, taken);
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
