import { apiRequest, bodyOrStatus } from './api.js';
import { fieldInvalid, joinDateTime } from './form-fields.js';

export const newItem = '+new';

const capitalize = (text) => text.charAt(0).toUpperCase() + text.slice(1);

const specs = {};

const clone = (value) => JSON.parse(JSON.stringify(value));

const isContainer = (value) => value !== null && typeof value === 'object';

function diff(saved, form, path = []) {
    if (isContainer(saved) && isContainer(form)) {
        const keys = new Set([...Object.keys(saved), ...Object.keys(form)]);
        return [...keys].flatMap((key) =>
            key in saved && key in form
                ? diff(saved[key], form[key], [...path, key])
                : [{ path: [...path, key], saved: saved[key], form: form[key] }],
        );
    }
    return saved === form ? [] : [{ path, saved, form }];
}

const getPath = (value, path) => path.reduce((node, key) => (isContainer(node) ? node[key] : undefined), value);

function formatValue(value) {
    if (value === undefined || value === null || value === '') {
        return '(not set)';
    }
    return isContainer(value) ? JSON.stringify(value) : String(value);
}

const ranges = [
    {
        min: 'min_duration_seconds',
        max: 'max_duration_seconds',
        invalid: (min, max) => min >= max,
        error: 'Min duration must be less than max duration',
    },
    {
        min: 'loop_min',
        max: 'loop_max',
        invalid: (min, max) => min > max,
        error: 'Loop min must not be more than loop max',
    },
];

function rangeErrors(blocks) {
    return ranges
        .filter(({ min, max, invalid }) =>
            blocks.some(
                ({ row }) =>
                    typeof row[min] === 'number' && typeof row[max] === 'number' && invalid(row[min], row[max]),
            ),
        )
        .map(({ error }) => error);
}

const pathLabel = (path) =>
    capitalize(
        path.map((key) => (/^\d+$/.test(key) ? `#${Number(key) + 1}` : String(key).replaceAll('_', ' '))).join(' › '),
    );

function formatField(field, value) {
    if (field?.type === 'bool' && value !== '') {
        return value === 'true' ? 'Yes' : 'No';
    }
    if (Array.isArray(value)) {
        return value.length > 0 ? value.join(', ') : '(none)';
    }
    return formatValue(value);
}

const isBlank = (value) => value === '' || value === null || (Array.isArray(value) && value.length === 0);

const startsWith = (path, prefix) => prefix.every((key, index) => String(path[index]) === String(key));

function owningBlock(blocks, path) {
    return blocks
        .filter((block) => startsWith(path, block.path))
        .reduce((best, block) => (best && best.path.length >= block.path.length ? best : block), undefined);
}

function reviewGroups(spec, draft) {
    if (spec.review) {
        return spec.review(draft.saved, draft.form);
    }
    const formBlocks = spec.blocks(draft.form);
    const savedBlocks = spec.blocks(draft.saved);
    const groups = new Map();
    for (const change of diff(draft.saved, draft.form)) {
        if (change.path.join('/') === 'name' && change.saved === '') {
            continue;
        }
        const removed = change.form === undefined || change.form === null;
        const block = owningBlock(removed ? savedBlocks : formBlocks, change.path);
        const whole = block !== undefined && block.path.length === change.path.length && isContainer(block.row);
        const key = block ? block.path.join('/') : '';
        if (!groups.has(key)) {
            groups.set(key, { key, title: block?.title ?? block?.label ?? '', status: 'changed', rows: [] });
        }
        const group = groups.get(key);
        if (whole) {
            group.status = removed ? 'removed' : 'added';
            const row = removed ? change.saved : change.form;
            group.rows = block.fields
                .filter((rowField) => !isBlank(row[rowField.key]))
                .map((rowField) => ({
                    label: rowField.label,
                    was: removed ? formatField(rowField, row[rowField.key]) : null,
                    now: removed ? null : formatField(rowField, row[rowField.key]),
                }));
            continue;
        }
        const rest = block ? change.path.slice(block.path.length) : change.path;
        const field = block?.fields.find((candidate) => String(candidate.key) === String(rest[0]));
        group.rows.push({
            label: field && rest.length === 1 ? field.label : pathLabel(rest),
            was: change.saved === undefined || isBlank(change.saved) ? null : formatField(field, change.saved),
            now: formatField(field, change.form),
        });
    }
    return [...groups.values()];
}

// At least 1, because a draft can differ in ways its review does not show, such as a rejected name.
const reviewCount = (groups) =>
    Math.max(
        1,
        groups.reduce((total, { status, rows }) => total + (status === 'changed' ? rows.length : 1), 0),
    );

export function registryEditor({
    path,
    prefix,
    flagsDefaults = false,
    list,
    kind,
    label,
    nameInput,
    toForm,
    toBody,
    blankForm,
    blocks = () => [],
    review,
    formErrors,
    afterSave,
    savedPath,
}) {
    const editor = `${prefix}Editor`;
    const form = `${prefix}Form`;
    const isNew = `${editor}IsNew`;
    const loading = `${editor}Loading`;
    const saving = `${editor}Saving`;
    const refreshing = `${editor}Refreshing`;
    const loadList = `load${capitalize(list)}`;
    const defaults = flagsDefaults ? `${prefix}Defaults` : null;

    specs[kind] = {
        path,
        list,
        defaults,
        label,
        toBody,
        blocks,
        review,
        formErrors,
        afterSave,
        savedPath,
        form,
        isNew,
        loading,
        saving,
        refreshing,
        loadList,
    };

    return {
        state: () => ({
            [list]: [],
            ...(defaults && { [defaults]: [] }),
            [isNew]: false,
            [loading]: false,
            [saving]: false,
            [refreshing]: false,
            [form]: blankForm(),
        }),

        methods: {
            async [loadList]() {
                try {
                    const response = await apiRequest(path, { errorMessage: bodyOrStatus });
                    const data = await response.json();
                    if (defaults) {
                        this[defaults] = data.filter((item) => item.default).map((item) => item.name);
                        this[list] = data.map((item) => item.name).sort();
                    } else {
                        this[list] = data.sort();
                    }
                } catch (error) {
                    console.error(`Failed to load ${label}s:`, error);
                    this.showToast(`Failed to load ${label}s: ${error.message}`, 'error');
                }
            },

            async [`open${capitalize(editor)}`](name) {
                const key = name ?? newItem;
                this[isNew] = name === null;
                this.draftReviewing = false;
                this.saveAsName = null;
                this[loading] = false;
                if (this[isNew]) {
                    this.focusWhenShown(`#${nameInput}`);
                }

                const draft = this.drafts[kind][key];
                if (draft && (this[isNew] || this.changeCount(kind, key) > 0)) {
                    this[form] = draft.form;
                    return;
                }
                if (this[isNew]) {
                    this.setDraft(kind, key, blankForm());
                    return;
                }

                this[form] = blankForm();
                this[loading] = true;
                try {
                    const response = await apiRequest(`${path}/${encodeURIComponent(name)}`, {
                        errorMessage: bodyOrStatus,
                    });
                    const data = await response.json();
                    if (this.isSelected(kind, name)) {
                        this.setDraft(kind, key, toForm(name, data));
                    }
                } catch (error) {
                    console.error(`Failed to load ${label}:`, error);
                    if (this.isSelected(kind, name)) {
                        this.showToast(`Failed to load ${label}: ${error.message}`, 'error');
                    }
                } finally {
                    if (this.isSelected(kind, name)) {
                        this[loading] = false;
                    }
                }
            },
        },
    };
}

export function drafts() {
    return {
        drafts: Object.fromEntries(Object.keys(specs).map((kind) => [kind, {}])),
        draftReviewing: false,
        saveAsName: null,
        fieldInvalid,
        joinDateTime,

        focusWhenShown(selector) {
            this.$nextTick(() =>
                requestAnimationFrame(() => {
                    const element = document.querySelector(selector);
                    if (element instanceof HTMLInputElement) {
                        element.select();
                    } else {
                        element?.focus();
                    }
                }),
            );
        },

        setDraft(kind, key, form) {
            this.drafts[kind][key] = { saved: clone(form), form };
            this[specs[kind].form] = this.drafts[kind][key].form;
        },

        isDefault(kind, name) {
            const defaults = specs[kind].defaults;
            return defaults !== null && this[defaults].includes(name);
        },

        openDraft(kind) {
            return this.route.kind === kind ? this.drafts[kind][this.route.name] : undefined;
        },

        editorStatus(kind) {
            const spec = specs[kind];
            return {
                saving: this[spec.saving],
                loading: this[spec.loading],
                isNew: this[spec.isNew],
            };
        },

        hasUnsavedDrafts() {
            return Object.entries(this.drafts).some(([kind, byKey]) =>
                Object.keys(byKey).some((key) => this.changeCount(kind, key) > 0),
            );
        },

        changeCount(kind, key) {
            const draft = this.drafts[kind][key];
            if (!draft) {
                return 0;
            }
            const count = diff(draft.saved, draft.form).length;
            return count > 0 && specs[kind].review ? reviewCount(reviewGroups(specs[kind], draft)) : count;
        },

        isChanged(kind, path) {
            const draft = this.openDraft(kind);
            if (!draft) {
                return false;
            }
            const saved = specs[kind].savedPath?.(draft, path) ?? path;
            const parent = getPath(draft.saved, saved.slice(0, -1));
            return (
                isContainer(parent) &&
                saved.at(-1) in parent &&
                diff(getPath(draft.saved, saved), getPath(draft.form, path)).length > 0
            );
        },

        sectionChangeCount(kind, path) {
            const draft = this.openDraft(kind);
            return draft ? diff(getPath(draft.saved, path), getPath(draft.form, path)).length : 0;
        },

        blocksInvalid(blocks) {
            return blocks.some(({ row, fields }) => fields.some((field) => fieldInvalid(field, row[field.key])));
        },

        wasValue(kind, path) {
            const draft = this.openDraft(kind);
            const saved = draft ? (specs[kind].savedPath?.(draft, path) ?? path) : path;
            return formatValue(getPath(draft?.saved, saved));
        },

        reviewGroups(kind) {
            const draft = this.openDraft(kind);
            return draft ? reviewGroups(specs[kind], draft) : [];
        },

        reviewTitle(kind) {
            const count = this.changeCount(kind, this.route.name);
            const changes = count === 1 ? '1 change' : `${count} changes`;
            const spec = specs[kind];
            return this[spec.isNew]
                ? `New ${spec.label} ${this[spec.form].name}`
                : `${changes} to ${spec.label} ${this.route.name}`;
        },

        nameInvalid(kind) {
            const spec = specs[kind];
            const name = this[spec.form].name;
            return this[spec.isNew] && (!/^[\w-]+$/.test(name) || this[spec.list].includes(name));
        },

        draftErrors(kind) {
            const draft = this.openDraft(kind);
            if (!draft) {
                return [];
            }
            const spec = specs[kind];
            const blocks = spec.blocks(draft.form);
            const errors = [...(spec.formErrors?.(draft.form) ?? []), ...rangeErrors(blocks)];
            if (this.nameInvalid(kind)) {
                errors.unshift('Name must be new and use only letters, digits, - and _');
            }
            if (this.blocksInvalid(blocks)) {
                errors.push('Fix the marked fields');
            }
            return errors;
        },

        reviewDraft(kind) {
            if (this.changeCount(kind, this.route.name) > 0 && this.draftErrors(kind).length === 0) {
                this.draftReviewing = true;
                this.focusWhenShown('#draft-apply');
            }
        },

        discardDraft(kind) {
            const draft = this.openDraft(kind);
            draft.form = clone(draft.saved);
            this[specs[kind].form] = draft.form;
            this.draftReviewing = false;
        },

        openSaveAs(kind, base = `${this.route.name}_copy`) {
            const taken = this[specs[kind].list];
            let name = base;
            for (let count = 2; taken.includes(name); count++) {
                name = `${base}${count}`;
            }
            this.saveAsName = name;
            this.focusWhenShown('#save-as-name');
        },

        saveAsInvalid(kind) {
            return this.saveAsError(kind) !== '';
        },

        saveAsError(kind) {
            if (this.changeCount(kind, this.route.name) > 0 && this.draftErrors(kind).length > 0) {
                return 'Fix the problems above first';
            }
            if (!/^[\w-]+$/.test(this.saveAsName)) {
                return 'Use only letters, digits, - and _';
            }
            return this[specs[kind].list].includes(this.saveAsName)
                ? `A ${specs[kind].label} named ${this.saveAsName} already exists`
                : '';
        },

        async saveAs(kind) {
            const spec = specs[kind];
            const draft = this.drafts[kind][this.route.name];
            const name = this.saveAsName;

            await this.runAction({
                saving: spec.saving,
                label: `saving ${spec.label} as ${name}`,
                request: () =>
                    apiRequest(`${spec.path}/${encodeURIComponent(name)}`, {
                        method: 'POST',
                        body: spec.toBody(draft.form),
                        errorMessage: bodyOrStatus,
                    }),
                onSuccess: async () => {
                    draft.form = clone(draft.saved);
                    this.saveAsName = null;
                    this.draftReviewing = false;
                    await this[spec.loadList]();
                    await spec.afterSave?.call(this);
                    this.openItem(kind, name);
                },
                success: `${capitalize(spec.label)} saved as ${name}`,
                failure: `Failed to save ${spec.label} as ${name}`,
            });
        },

        registryRefreshing(kind) {
            return this[specs[kind].refreshing];
        },

        async refreshRegistry(kind) {
            const spec = specs[kind];

            await this.runAction({
                saving: spec.refreshing,
                label: `refreshing ${spec.label}s`,
                request: () => apiRequest(spec.path, { method: 'POST', errorMessage: bodyOrStatus }),
                onSuccess: async () => {
                    await this[spec.loadList]();
                    await spec.afterSave?.call(this);
                },
                success: `${capitalize(spec.label)}s refreshed`,
                failure: `Failed to refresh ${spec.label}s`,
            });
        },

        async applyDraft(kind) {
            const spec = specs[kind];
            const key = this.route.name;
            const draft = this.drafts[kind][key];
            const name = draft.form.name;

            await this.runAction({
                saving: spec.saving,
                label: `saving ${spec.label}`,
                request: () =>
                    apiRequest(`${spec.path}/${encodeURIComponent(name)}`, {
                        method: key === newItem ? 'POST' : 'PUT',
                        body: spec.toBody(draft.form),
                        errorMessage: bodyOrStatus,
                    }),
                onSuccess: async () => {
                    draft.saved = clone(draft.form);
                    if (key === newItem) {
                        delete this.drafts[kind][newItem];
                        this.drafts[kind][name] = draft;
                        if (this.isSelected(kind, newItem)) {
                            this[spec.isNew] = false;
                            this.replaceRoute({ view: 'edit', kind, name });
                        }
                    }
                    await this[spec.loadList]();
                    await spec.afterSave?.call(this, key === newItem ? name : null);
                },
                success: `${capitalize(spec.label)} saved`,
                failure: `Failed to save ${spec.label}`,
            });
            this.draftReviewing = false;
        },
    };
}
