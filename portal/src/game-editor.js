import { addValue, rejectedNames, removeValue, typeName } from './game-editor-names.js';
import {
    actionFields,
    actionOptions,
    actionTypes,
    addOption,
    addValue,
    blankAction,
    blankCondition,
    blankGame,
    blankRule,
    blankValue,
    choiceOptions,
    comparisonOptions,
    gameFromServer,
    gameToServer,
    isCustomEmoji,
    rejectedNames,
    removeOption,
    removeValue,
    renameOption,
    retypeValue,
    rightType,
    settleAction,
    settleCondition,
    triggerLabels,
    varOptions,
} from './game-editor-rules.js';
import {
    retypeValue,
    slotFits,
    slotFromKey,
    slotGroups,
    slotKey,
    takesTyped,
    triggerLabels,
    typedFits,
    typedInput,
    typeKey,
    typeName,
    typeOption,
    typeOptions,
    valueKinds,
    varOptions,
} from './game-editor-model.js';
import { valueText } from './game-settings.js';
import { registryEditor } from './registry-editor.js';

const reviewField = (key, label) => ({ key, label, optional: true });

const blocks = (form) => [
    ...Object.values(valueKinds).flatMap(({ list, start, label: title, startLabel }) =>
        form[list].map((row, index) => ({
            row,
            fields: [reviewField('name', 'Name'), reviewField('type', 'Type'), reviewField(start, startLabel)],
            title: `${title}: ${row.name}`,
            path: [list, index],
        })),
    ),
    ...form.triggers.flatMap((trigger, index) => {
        const title = `When ${triggerLabels[trigger.on]}`;
        const path = ['triggers', index];
        return [
            { row: trigger, fields: [], title, path },
            ...trigger.rules.map((row, ruleIndex) => ({
                row,
                fields: [],
                title: `${title}, rule ${ruleIndex + 1}`,
                path: [...path, 'rules', ruleIndex],
            })),
        ];
    }),
];

const formErrors = (form) =>
    rejectedNames(form).map(({ name }) => `The new name of '${name}' must be unused and not empty, without braces`);

const rowKeys = new WeakMap();
let lastRowKey = 0;

const gameEditor = registryEditor({
    path: '/api/games',
    prefix: 'game',
    nameInput: 'game-editor-name',
    list: 'gameNames',
    kind: 'games',
    label: 'game',
    toForm: gameFromServer,
    toBody: gameToServer,
    blankForm: blankGame,
    blocks,
    formErrors,
    copyErrors: formErrors,
});

// Keeps a picked value that is no longer there visible in its picker.
const withPicked = (options, value, name) =>
    options.some((option) => option.value === value) ? options : [{ value, label: `${name} (not found)` }, ...options];

// The parts below back the templates in edit-games-parts.html. Each takes a function
// that returns its place in the form, so that it follows rows that move or change.
const parts = {
    // valueAt() returns { owner, key, type, label, placed }. A null type takes the value as it is.
    // `placed` is true in the settings form of a guild, which can also take the guild's own values.
    gameValue: (valueAt) => ({
        valueAt,

        typedInput() {
            const { owner, key, type } = this.valueAt();
            return typedInput(owner[key], type);
        },

        typedFits() {
            const { owner, key, type } = this.valueAt();
            return typedFits(owner[key], type);
        },

        typedValue() {
            const { owner, key } = this.valueAt();
            return owner[key];
        },

        setTyped(text) {
            const { owner, key } = this.valueAt();
            owner[key] = text === '' ? null : text;
        },

        pickOptions() {
            const { type } = this.valueAt();
            const kind = typeKey(type);
            const value = this.typedValue();
            const names = { choice: choiceOptions(type), playlist: this.playlists }[kind];
            const options = names?.map((name) => ({ value: name, label: name })) ?? this.guildChoices[kind];
            if (kind === 'playlist') {
                return withPicked([{ value: '', label: '(none)' }, ...options], value ?? '', value);
            }
            return value === null
                ? [{ value: '', label: `Choose a ${kind}` }, ...options]
                : withPicked(options, value, valueText(value, type));
        },

        emojiOptions() {
            const value = this.typedValue();
            const options = this.valueAt().placed ? this.guildChoices.emoji : [];
            return isCustomEmoji(value) ? withPicked(options, value, valueText(value, 'emoji')) : options;
        },

        hasCustomEmoji() {
            return isCustomEmoji(this.typedValue());
        },

        itemAt(index) {
            const { type, label, placed } = this.valueAt();
            return {
                owner: this.typedValue(),
                key: index,
                type: type.list,
                label: `${label}, item ${index + 1}`,
                placed,
            };
        },

        addItem(button) {
            this.typedValue().push(blankValue(this.valueAt().type.list));
            this.$nextTick(() => button.previousElementSibling.lastElementChild.querySelector('input, select').focus());
        },

        removeItem(index) {
            this.typedValue().splice(index, 1);
        },
    }),

    gameSlot: (slotAt) => ({
        slotAt,

        slot() {
            const { owner, key } = this.slotAt();
            return owner[key];
        },

        slotKey() {
            return slotKey(this.slot());
        },

        slotTyped() {
            const { typed, expected } = this.slotAt();
            return (typed || this.slotKey() === 'value') && (expected === null || takesTyped(expected));
        },

        // True while the picker has no option for what the slot holds.
        slotUnpicked() {
            const { on, expected } = this.slotAt();
            return (
                !(this.slotKey() === 'value' && this.slotTyped()) && !slotFits(this.gameForm, on, this.slot(), expected)
            );
        },

        slotGroups() {
            const { on, expected } = this.slotAt();
            return slotGroups(this.gameForm, on, expected);
        },

        pickSlot(picked) {
            const { owner, key, expected, changed } = this.slotAt();
            owner[key] = slotFromKey(picked, expected);
            changed?.();
        },
    }),

    gameCondition: (conditionAt) => ({
        conditionAt,

        // Alpine calls a function that an attribute returns, so attributes cannot test `remove` directly.
        conditionRemovable() {
            return this.conditionAt().remove !== undefined;
        },

        condition() {
            return this.conditionAt().condition;
        },

        comparisonOptions() {
            return comparisonOptions(this.gameForm, this.condition());
        },

        setComparison(op) {
            this.condition().op = op;
            this.settleCondition();
        },

        settleCondition() {
            const { condition, on } = this.conditionAt();
            settleCondition(this.gameForm, on, condition);
        },

        rightType() {
            return rightType(this.gameForm, this.condition());
        },
    }),

    gameActions: (actionsAt) => ({
        actionsAt,

        actionOptions(action) {
            return actionOptions(this.gameForm, this.actionsAt().on, action.type);
        },

        actionFields(action) {
            return actionFields(this.actionsAt().on, action.type);
        },

        setActionType(index, type) {
            const { actions, on } = this.actionsAt();
            actions[index] = blankAction(this.gameForm, on, type);
        },

        addAction() {
            const { actions, on } = this.actionsAt();
            actions.push(blankAction(this.gameForm, on, 'send'));
        },

        removeAction(index) {
            this.actionsAt().actions.splice(index, 1);
        },

        fieldType(action, field) {
            return field.type(this.gameForm, action);
        },

        varOptions(field) {
            return varOptions(this.gameForm, field);
        },

        setActionVar(action, name) {
            action.var = name;
            settleAction(this.gameForm, this.actionsAt().on, action);
        },
    }),
};

export function gameEditorState() {
    return {
        ...gameEditor.state(),
        ...gameEditor.methods,
        ...parts,
        gameValueKinds: Object.entries(valueKinds).map(([kind, spec]) => ({ kind, types: typeOptions(kind), ...spec })),
        gameTypeOption: typeOption,
        gameTakesTyped: takesTyped,
        gameChoiceOptions: choiceOptions,
        addGameOption: addOption,
        renameGameOption: renameOption,
        removeGameOption: removeOption,

        gameActionTypes: actionTypes,

        gameTriggerLabel(on) {
            return triggerLabels[on];
        },

        gameRowKey(row) {
            if (!rowKeys.has(row)) {
                lastRowKey += 1;
                rowKeys.set(row, lastRowKey);
            }
            return rowKeys.get(row);
        },

        nameGameValue(item, text) {
            typeName(this.gameForm, item, text);
        },

        retypeGameValue(kind, item, type) {
            retypeValue(kind, item, type);
        },

        addGameValue(kind) {
            addValue(this.gameForm, kind);
        },

        removeGameValue(kind, item) {
            removeValue(this.gameForm, kind, item);
        },

        unusedGameTriggers() {
            return Object.entries(triggerLabels)
                .filter(([on]) => !this.gameForm.triggers.some((trigger) => trigger.on === on))
                .map(([value, label]) => ({ value, label }));
        },

        addGameTrigger(on) {
            this.gameForm.triggers.push({ on, rules: [] });
        },

        addGameRule(trigger) {
            trigger.rules.push(blankRule());
        },

        moveGameRule(trigger, index, step, button) {
            const [rule] = trigger.rules.splice(index, 1);
            trigger.rules.splice(index + step, 0, rule);
            this.$nextTick(() => {
                const target = button.disabled
                    ? [...button.parentElement.children].find((other) => !other.disabled)
                    : button;
                target.focus();
            });
        },

        newGameCondition(trigger) {
            return blankCondition(this.gameForm, trigger.on);
        },
    };
}
