import { commandTypes } from './bot-commands.js';
import { putAside, timerActions, timerTriggers } from './game-editor-rules.js';
import {
    blankValue,
    changedSetting,
    messageDetails,
    namedKinds,
    quoted,
    quotedAfter,
    readsInScript,
    scriptReads,
    slotKey,
    slotReads,
    valueKinds,
} from './game-editor-types.js';

const timersInScript = quotedAfter('\\b(?:start|cancel)_timer\\(');

const startsInScript = quotedAfter('\\bstart_timer\\(');

const renameInScript = (code, pattern, from, to) =>
    code.replace(pattern, (whole, before, name) => (name === quoted(from) ? before + quoted(to) : whole));

const nodesIn = (node) =>
    node === null || typeof node !== 'object'
        ? []
        : [node, ...Object.values(node).flatMap(nodesIn), ...nodesIn(putAside.get(node) ?? null)];

const scriptsOf = (node) => ['script', 'code'].filter((key) => typeof node[key] === 'string').map((key) => [node, key]);

const scriptsIn = (node) =>
    node === null || typeof node !== 'object' ? [] : [...scriptsOf(node), ...Object.values(node).flatMap(scriptsIn)];

export function saveAsNamed(form, owner, key, name) {
    form.named.push({ name, formula: owner[key] });
    owner[key] = { named: name };
}

export function mentionedNamed(form, text) {
    const names = [...text.matchAll(inBraces)].map(([, inner]) => inner.trim());
    return form.named.filter(({ name }) => names.includes(name));
}

const inBraces = /\{([^}]*)\}/g;

const dialogueTexts = ['intro', 'text', 'label', 'no_match'];

function textsWithBraces(node) {
    if (node.type === 'send') {
        return [[node, 'text']];
    }
    if (node.type === undefined) {
        return dialogueTexts.filter((key) => typeof node[key] === 'string').map((key) => [node, key]);
    }
    if (node.type !== 'command') {
        return [];
    }
    return commandTypes[node.command].fields
        .filter(({ key, braces }) => braces && typeof node.fields[key]?.value === 'string')
        .map(({ key }) => [node.fields[key], 'value']);
}

export function unusedNamed(form) {
    const { named, ...rules } = form;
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
    visit(rules);
    return named.filter(({ name }) => !found.has(slotKey({ named: name })));
}

const allValues = (form) => [...form.settings, ...form.vars, ...form.named];

export function nameAllowed(form, name, item) {
    const others = [...Object.values(messageDetails), ...allValues(form).filter((other) => other !== item)];
    return name !== '' && !/[{}]/.test(name) && !others.some((other) => other.name === name);
}

const startedTimers = (form) => {
    const names = timerActions(form)
        .filter(({ type }) => type === 'start_timer')
        .map((action) => action.timer);
    const written = scriptsIn(form.triggers).flatMap(([owner, key]) => [...owner[key].matchAll(startsInScript)]);
    return [...names, ...written.map(([, , name]) => name)];
};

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

export function freeName(base, taken) {
    let name = base;
    for (let count = 2; taken.includes(name); count++) {
        name = `${base} ${count}`;
    }
    return name;
}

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
    for (const node of nodesIn(form)) {
        renameReads(node, kind, item.name, to);
    }
    item.name = to;
}

export const rejectedNames = (form) =>
    [...allValues(form), ...(form.triggers ?? [])].filter((item) => item.rejectedName !== undefined);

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
