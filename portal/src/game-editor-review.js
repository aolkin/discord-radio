import { comparisons, renameValue, slotName, triggerLabels, valueKinds, valueTypes } from './game-editor-model.js';

const capitalize = (text) => text.charAt(0).toUpperCase() + text.slice(1);

function typedText(value) {
    if (typeof value === 'boolean') {
        return value ? 'yes' : 'no';
    }
    return typeof value === 'string' ? `"${value}"` : String(value);
}

const slotText = (slot) => ('value' in slot ? typedText(slot.value) : slotName(slot));

function conditionText({ left, op, right, not }) {
    const text = [slotText(left), comparisons[op].label, right && slotText(right)].filter(Boolean).join(' ');
    return not ? `not (${text})` : text;
}

const actionTexts = {
    send: ({ text, reply }) => `send ${typedText(text)}${reply ? ' as a reply' : ''}`,
    react: ({ emoji }) => `react with ${'value' in emoji ? emoji.value : slotName(emoji)}`,
    set: (action) => `set ${action.var} to ${slotText(action.value)}`,
    increase: (action) => `increase ${action.var} by ${slotText(action.by)}`,
    deactivate: () => 'turn the game off',
};

const conditionsText = ({ join, conditions }) =>
    conditions.length === 0 ? 'always' : conditions.map(conditionText).join(join === 'all' ? ' and ' : ' or ');

const actionsText = ({ actions }) =>
    actions.length === 0
        ? 'nothing (ignore it)'
        : actions.map((action) => actionTexts[action.type](action)).join(', then ');

const valueRows = (start, startLabel) => (item) => [
    ['Name', item.name],
    ['Type', valueTypes[item.type].label],
    [startLabel, item[start] === '' ? '(empty)' : typedText(item[start])],
];

const ruleRows = (rule) => [
    ['If', conditionsText(rule)],
    ['Then', actionsText(rule)],
];

function changedRows(savedRows, formRows) {
    return formRows.flatMap(([label, now], index) => {
        const was = savedRows[index][1];
        return was === now ? [] : [{ label, was, now }];
    });
}

const wholeRows = (rows, side) => rows.map(([label, text]) => ({ label, was: null, now: null, [side]: text }));

function listGroups({ kind, saved, form, title, rows }) {
    const kept = (list, others) => list.filter((item) => others.some((other) => other.id === item.id));
    const savedOrder = kept(saved, form).map((item) => item.id);
    const formOrder = kept(form, saved).map((item) => item.id);
    const changes = form.map((item, index) => {
        const key = `${kind}/${item.id}`;
        const before = saved.findIndex((other) => other.id === item.id);
        if (before === -1) {
            return { key, title: title(item, index), status: 'added', rows: wholeRows(rows(item), 'now') };
        }
        const moved = savedOrder.indexOf(item.id) !== formOrder.indexOf(item.id) && before !== index;
        return {
            key,
            title: title(item, index),
            status: 'changed',
            rows: [
                ...(moved ? [{ label: 'Position', was: `rule ${before + 1}`, now: `rule ${index + 1}` }] : []),
                ...changedRows(rows(saved[before]), rows(item)),
            ],
        };
    });
    const removed = saved
        .map((item, index) => ({ item, index }))
        .filter(({ item }) => !savedOrder.includes(item.id))
        .map(({ item, index }) => ({
            key: `${kind}/${item.id}`,
            title: title(item, index),
            status: 'removed',
            rows: wholeRows(rows(item), 'was'),
        }));
    return [...changes, ...removed].filter((group) => group.rows.length > 0);
}

/** The saved game with the form's names, so that a rename shows up only where the name is declared. */
function withFormNames(saved, form) {
    const renamed = JSON.parse(JSON.stringify(saved));
    const renames = Object.entries(valueKinds).flatMap(([kind, { list }]) =>
        renamed[list].flatMap((item) => {
            const to = form[list].find((other) => other.id === item.id)?.name ?? item.name;
            return to === item.name ? [] : [{ kind, item, to }];
        }),
    );
    // Two values can swap names, so each one first gets a name that no value can have.
    for (const { kind, item } of renames) {
        renameValue(renamed, kind, item, `{${item.id}`);
    }
    for (const { kind, item, to } of renames) {
        renameValue(renamed, kind, item, to);
    }
    return renamed;
}

/** What the draft changes, per setting, var, trigger and rule. */
export function gameReview(saved, form) {
    const values = Object.entries(valueKinds).flatMap(([kind, { list, start, startLabel }]) =>
        listGroups({
            kind,
            saved: saved[list],
            form: form[list],
            title: (item) => `${capitalize(kind)}: ${item.name}`,
            rows: valueRows(start, startLabel),
        }),
    );
    const { triggers: savedTriggers } = withFormNames(saved, form);
    const triggers = Object.entries(triggerLabels).flatMap(([on, label]) => {
        const before = savedTriggers.find((trigger) => trigger.on === on);
        const after = form.triggers.find((trigger) => trigger.on === on);
        const title = capitalize(label);
        const wholeTrigger =
            Boolean(before) === Boolean(after)
                ? []
                : [{ key: on, title: `Trigger: ${label}`, status: after ? 'added' : 'removed', rows: [] }];
        return [
            ...wholeTrigger,
            ...listGroups({
                kind: on,
                saved: before?.rules ?? [],
                form: after?.rules ?? [],
                title: (_rule, index) => `${title}, rule ${index + 1}`,
                rows: ruleRows,
            }),
        ];
    });
    return [...values, ...triggers];
}
